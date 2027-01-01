mod costs;
mod observability;
mod server_metadata;
mod spans;
pub use costs::{
    CostBreakdown, CostEventFilter, CostEventSelection, ServerConfig, SqliteCostSink,
    SqlitePricingConfigSource, TaskCostSummary, Tenant,
};
pub use server_metadata::redact_server_url;
pub use spans::{SpanRecord, SqliteSpanExporter};

use async_trait::async_trait;
use futures::TryStreamExt;
use mcp_lens_core::{
    MetricsSummary, RequestSpan, SpanStore, StorageError, Summary, cost::CostEvent,
};
use observability::{Operation, StorageMetrics};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{SqlitePool, migrate::Migrator};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

#[derive(Clone, Debug)]
pub struct SqliteStore {
    pool: SqlitePool,
    metrics: Arc<StorageMetrics>,
}

fn storage_error(error: impl std::error::Error + Send + Sync + 'static) -> StorageError {
    StorageError(Box::new(error))
}

pub fn epoch_millis(time: SystemTime) -> Result<i64, StorageError> {
    let millis = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i128::try_from(duration.as_millis()).map_err(storage_error)?,
        Err(error) => -i128::try_from(error.duration().as_millis()).map_err(storage_error)?,
    };
    i64::try_from(millis).map_err(storage_error)
}

impl SqliteStore {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let max = match std::env::var("MCP_LENS_SQLITE_MAX_CONNECTIONS") {
            Ok(value) => value.parse().map_err(storage_error)?,
            Err(std::env::VarError::NotPresent) => 8,
            Err(error) => return Err(storage_error(error)),
        };
        Self::open_with_max(path, max).await
    }

    pub async fn open_with_max(
        path: impl AsRef<Path>,
        max_connections: u32,
    ) -> Result<Self, StorageError> {
        if max_connections == 0 {
            return Err(storage_error(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "maximum SQLite connections must be positive",
            )));
        }
        let path = path.as_ref();
        let mut options = SqliteConnectOptions::new()
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        if path == Path::new(":memory:") {
            options = options
                .filename(format!("file:mcp-lens-{}", uuid::Uuid::new_v4()))
                .in_memory(true)
                .shared_cache(true);
        } else {
            options = options.filename(path);
        }
        let mut pool_options = SqlitePoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(5));
        if path == Path::new(":memory:") {
            pool_options = pool_options
                .min_connections(1)
                .idle_timeout(None)
                .max_lifetime(None);
        }
        let pool = pool_options
            .connect_with(options)
            .await
            .map_err(storage_error)?;
        if let Err(error) = MIGRATOR.run(&pool).await {
            pool.close().await;
            return Err(storage_error(error));
        }
        let store = Self {
            pool,
            metrics: Arc::new(StorageMetrics::default()),
        };
        if let Err(error) = store.redact_stored_server_metadata().await {
            store.close().await;
            return Err(error);
        }
        Ok(store)
    }

    pub fn prometheus_metrics(&self) -> String {
        self.metrics.prometheus()
    }

    pub fn record_retention_run(&self, success: bool) {
        self.metrics.record_retention_run(success);
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub async fn retain_before(&self, cutoff: i64) -> Result<RetentionResult, StorageError> {
        self.metrics.observe(Operation::RetainBefore, async {
        let mut result = RetentionResult::default();
        loop {
            let mut tx = self.pool.begin().await.map_err(storage_error)?;
            let deleted = sqlx::query!("DELETE FROM cost_events WHERE id IN (SELECT id FROM cost_events WHERE timestamp < ? ORDER BY timestamp, id LIMIT 10000)", cutoff)
                .execute(&mut *tx).await.map_err(storage_error)?.rows_affected();
            tx.commit().await.map_err(storage_error)?;
            result.cost_events += deleted;
            if deleted > 0 {
                result.batches += 1;
                tracing::info!(table = "cost_events", rows = deleted, "retention batch");
            }
            if deleted < 10000 {
                break;
            }
        }
        loop {
            let mut tx = self.pool.begin().await.map_err(storage_error)?;
            let deleted = sqlx::query!("DELETE FROM spans WHERE rowid IN (SELECT rowid FROM spans WHERE end_timestamp < ? ORDER BY end_timestamp, rowid LIMIT 10000)", cutoff)
                .execute(&mut *tx).await.map_err(storage_error)?.rows_affected();
            tx.commit().await.map_err(storage_error)?;
            result.spans += deleted;
            if deleted > 0 {
                result.batches += 1;
                tracing::info!(table = "spans", rows = deleted, "retention batch");
            }
            if deleted < 10000 {
                break;
            }
        }
        loop {
            let mut tx = self.pool.begin().await.map_err(storage_error)?;
            let deleted = sqlx::query!("DELETE FROM request_spans WHERE id IN (SELECT id FROM request_spans WHERE CAST(unixepoch(recorded_at) AS INTEGER) * 1000 < ? ORDER BY recorded_at, id LIMIT 10000)", cutoff)
                .execute(&mut *tx).await.map_err(storage_error)?.rows_affected();
            tx.commit().await.map_err(storage_error)?;
            result.request_spans += deleted;
            if deleted > 0 {
                result.batches += 1;
                tracing::info!(table = "request_spans", rows = deleted, "retention batch");
            }
            if deleted < 10000 {
                break;
            }
        }
        Ok(result)
        }).await
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct RetentionResult {
    pub cost_events: u64,
    pub spans: u64,
    pub request_spans: u64,
    pub batches: u64,
}

#[async_trait]
impl SpanStore for SqliteStore {
    async fn record(&self, span: &RequestSpan) -> Result<(), StorageError> {
        self.metrics.observe(Operation::RecordRequestSpan, async {
        let status = i64::from(span.status);
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        sqlx::query!("INSERT INTO request_spans (method, status, duration_micros, cost_microusd) VALUES (?, ?, ?, ?)", span.method, status, span.duration_micros, span.cost_microusd)
            .execute(&mut *tx).await.map_err(storage_error)?;
        tx.commit().await.map_err(storage_error)?;
        Ok(())
        }).await
    }

    async fn summary(&self) -> Result<Summary, StorageError> {
        self.metrics
            .observe(Operation::RequestSummary, async {
                let mut summary = Summary::default();
                let mut rows = sqlx::query!("SELECT status, cost_microusd FROM request_spans")
                    .fetch(&self.pool);
                while let Some(row) = rows.try_next().await.map_err(storage_error)? {
                    summary.requests += 1;
                    summary.http_errors += i64::from(row.status >= 400);
                    if let Some(cost) = row.cost_microusd {
                        summary.attributed_requests += 1;
                        costs::accumulate_cost(&mut summary.cost_microusd, cost)?;
                    }
                }
                Ok(summary)
            })
            .await
    }

    async fn metrics_summary(
        &self,
        tenant_id: &str,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<MetricsSummary, StorageError> {
        self.metrics.observe(Operation::MetricsSummary, async {
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        let row = sqlx::query!(
            "WITH filtered AS (
                SELECT latency_ms, status FROM cost_events
                WHERE tenant_id = ? AND timestamp BETWEEN ? AND ?
            ), aggregated AS (
                SELECT COUNT(*) AS calls,
                    SUM(status <> 'ok') AS failures, SUM(status = 'timeout') AS timeouts
                FROM filtered
            )
            SELECT calls AS \"total_calls!: i64\",
                COALESCE((
                    SELECT latency_ms FROM filtered ORDER BY latency_ms LIMIT 1
                    OFFSET (SELECT calls / 100 * 95 + calls % 100 * 95 / 100 FROM aggregated)
                ),0) AS \"p95!: i64\",
                COALESCE(failures,0) AS \"failures!: i64\", COALESCE(timeouts,0) AS \"timeouts!: i64\"
            FROM aggregated",
            tenant_id, from_ms, to_ms
        ).fetch_one(&mut *tx).await.map_err(storage_error)?;
        let mut total_cost = 0;
        {
            let mut costs = sqlx::query!("SELECT cost_micro_cents FROM cost_events WHERE tenant_id = ? AND timestamp BETWEEN ? AND ?", tenant_id, from_ms, to_ms)
                .fetch(&mut *tx);
            while let Some(row) = costs.try_next().await.map_err(storage_error)? {
                costs::accumulate_cost(&mut total_cost, row.cost_micro_cents)?;
            }
        }
        tx.commit().await.map_err(storage_error)?;
        Ok(MetricsSummary {
            total_calls: u64::try_from(row.total_calls).map_err(storage_error)?,
            total_cost_micro_cents: total_cost,
            p95_latency_ms: u64::try_from(row.p95).map_err(storage_error)?,
            failure_count: u64::try_from(row.failures).map_err(storage_error)?,
            timeout_count: u64::try_from(row.timeouts).map_err(storage_error)?,
        })
        }).await
    }

    async fn get_cost_event(&self, tool_call_id: &str) -> Result<Option<CostEvent>, StorageError> {
        self.metrics
            .observe(Operation::GetCostEvent, async {
                costs::get_cost_event(self, tool_call_id).await
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn storage_metrics_report_actual_shared_store_failures() {
        use mcp_lens_core::cost::CostSink;
        use opentelemetry_sdk::trace::SpanExporter;

        let store = SqliteStore::open_with_max(":memory:", 2).await.unwrap();
        let clone = store.clone();
        let sink = SqliteCostSink::new(&store);
        let cache = SqlitePricingConfigSource::load(&store).await.unwrap();
        let exporter = SqliteSpanExporter::new(&store);

        assert!(store.get_tenant("default").await.unwrap().is_some());
        sink.record(crate::phase4_tests::event(1)).await.unwrap();
        exporter.export(vec![]).await.unwrap();
        assert!(store.retain_before(0).await.is_ok());
        store.record_retention_run(true);
        store.close().await;
        assert!(clone.get_tenant("default").await.is_err());
        assert!(sink.record(crate::phase4_tests::event(2)).await.is_err());
        assert!(cache.refresh().await.is_err());
        assert!(exporter.export(vec![]).await.is_err());
        assert!(store.retain_before(0).await.is_err());
        store.record_retention_run(false);
        let text = clone.prometheus_metrics();
        for expected in [
            "mcp_lens_storage_errors_total{operation=\"get_tenant\"} 1",
            "mcp_lens_storage_errors_total{operation=\"record_cost_event\"} 1",
            "mcp_lens_storage_errors_total{operation=\"refresh_pricing\"} 1",
            "mcp_lens_storage_errors_total{operation=\"record_spans\"} 1",
            "mcp_lens_storage_errors_total{operation=\"retain_before\"} 1",
            "mcp_lens_storage_errors_total{operation=\"record_request_span\"} 0",
            "mcp_lens_retention_runs_total{status=\"success\"} 1",
            "mcp_lens_retention_runs_total{status=\"error\"} 1",
        ] {
            assert!(text.lines().any(|line| line == expected), "{text}");
        }
    }

    #[tokio::test]
    async fn persists_and_aggregates_requests() {
        let store = SqliteStore::open(":memory:").await.unwrap();
        assert_eq!(store.summary().await.unwrap(), Summary::default());
        for (status, cost) in [(200, Some(125)), (500, None)] {
            let span = RequestSpan::finished("POST", status, Duration::from_millis(1), cost);
            store.record(&span).await.unwrap();
        }
        assert_eq!(
            store.summary().await.unwrap(),
            Summary {
                requests: 2,
                http_errors: 1,
                attributed_requests: 1,
                cost_microusd: 125,
            }
        );
    }
}

#[cfg(test)]
mod phase4_tests;

#[cfg(test)]
mod dashboard_tests;

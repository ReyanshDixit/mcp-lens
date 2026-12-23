use crate::{
    SqliteStore,
    observability::{Operation, StorageMetrics},
    storage_error,
};
use async_trait::async_trait;
use futures::TryStreamExt;
use mcp_lens_core::{
    StorageError,
    cost::{
        CallStatus, CallerIdentity, CostError, CostEvent, CostSink, PricingConfigSource, TaskId,
    },
    pricing::{CostSource, PricingModel},
};
use sqlx::SqlitePool;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::Duration,
};
use tokio::sync::RwLock;

fn status_text(status: CallStatus) -> &'static str {
    match status {
        CallStatus::Ok => "ok",
        CallStatus::Error => "error",
        CallStatus::Timeout => "timeout",
    }
}

fn source_text(source: CostSource) -> &'static str {
    match source {
        CostSource::Annotation => "annotation",
        CostSource::PricingModel => "pricing_model",
    }
}

fn invalid(message: &str) -> StorageError {
    storage_error(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message,
    ))
}

pub(crate) fn accumulate_cost(total: &mut i128, cost: i64) -> Result<(), StorageError> {
    *total = total
        .checked_add(i128::from(cost))
        .ok_or_else(|| invalid("cost total exceeds i128"))?;
    Ok(())
}

fn busy(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .and_then(|code| code.parse::<i32>().ok())
        .is_some_and(|code| matches!(code & 0xff, 5 | 6))
}

pub struct SqliteCostSink {
    pool: SqlitePool,
    metrics: Arc<StorageMetrics>,
    #[cfg(test)]
    retry_count: std::sync::atomic::AtomicUsize,
}

impl SqliteCostSink {
    pub fn new(store: &SqliteStore) -> Self {
        Self {
            pool: store.pool.clone(),
            metrics: store.metrics.clone(),
            #[cfg(test)]
            retry_count: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    async fn insert(
        &self,
        id: &str,
        event: &CostEvent,
        correlation: (&str, &str, Option<&TaskId>),
        model: Option<&str>,
        latency: i64,
    ) -> Result<(), sqlx::Error> {
        let (trace_id, span_id, task_id) = correlation;
        let task_id = task_id.map(TaskId::as_str);
        let source = source_text(event.cost_source);
        let status = status_text(event.status);
        let mut tx = self.pool.begin().await?;
        sqlx::query!("INSERT INTO cost_events (id, tenant_id, tool_call_id, trace_id, span_id, server_name, tool_name, caller_subject, caller_email, caller_role, pricing_model_json, cost_source, cost_micro_cents, latency_ms, status, timestamp, task_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            id, event.tenant_id, event.tool_call_id, trace_id, span_id, event.server_name, event.tool_name, event.caller.subject, event.caller.email, event.caller.role, model, source, event.cost_micro_cents, latency, status, event.timestamp, task_id)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

#[async_trait]
impl CostSink for SqliteCostSink {
    async fn record(&self, event: CostEvent) -> Result<(), CostError> {
        self.record_with_task_id(event, None).await
    }

    async fn record_with_task_id(
        &self,
        event: CostEvent,
        task_id: Option<&TaskId>,
    ) -> Result<(), CostError> {
        self.metrics
            .observe(Operation::RecordCostEvent, async {
                let trace_id = event
                    .trace_id
                    .as_deref()
                    .ok_or_else(|| CostError::Sink("missing trace_id".into()))?;
                let span_id = event
                    .span_id
                    .as_deref()
                    .ok_or_else(|| CostError::Sink("missing span_id".into()))?;
                let model = event
                    .pricing_model
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|error| CostError::Sink(error.to_string()))?;
                let latency = i64::try_from(event.latency_ms)
                    .map_err(|error| CostError::Sink(error.to_string()))?;
                let id = uuid::Uuid::new_v4().to_string();
                let mut delays = [10, 50, 250].into_iter();
                loop {
                    match self
                        .insert(
                            &id,
                            &event,
                            (trace_id, span_id, task_id),
                            model.as_deref(),
                            latency,
                        )
                        .await
                    {
                        Ok(()) => return Ok(()),
                        Err(error) if busy(&error) => {
                            let Some(delay) = delays.next() else {
                                return Err(CostError::Sink(error.to_string()));
                            };
                            #[cfg(test)]
                            self.retry_count
                                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            tracing::debug!(delay_ms = delay, "retrying contended cost write");
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                        }
                        Err(error) => return Err(CostError::Sink(error.to_string())),
                    }
                }
            })
            .await
    }
}

type ModelMap = HashMap<String, HashMap<Option<String>, PricingModel>>;

pub struct SqlitePricingConfigSource {
    pool: SqlitePool,
    metrics: Arc<StorageMetrics>,
    models: RwLock<ModelMap>,
}

impl SqlitePricingConfigSource {
    pub async fn load(store: &SqliteStore) -> Result<Self, CostError> {
        let source = Self {
            pool: store.pool.clone(),
            metrics: store.metrics.clone(),
            models: RwLock::new(HashMap::new()),
        };
        source.refresh().await?;
        Ok(source)
    }

    pub async fn refresh(&self) -> Result<(), CostError> {
        self.metrics
            .observe(Operation::RefreshPricing, async {
                let rows =
                    sqlx::query!("SELECT server_name, tool_name, model_json FROM pricing_models")
                        .fetch_all(&self.pool)
                        .await
                        .map_err(|error| CostError::PricingConfig(error.to_string()))?;
                let mut models = ModelMap::new();
                for row in rows {
                    let model = serde_json::from_str(&row.model_json)
                        .map_err(|error| CostError::PricingConfig(error.to_string()))?;
                    models
                        .entry(row.server_name)
                        .or_default()
                        .insert(row.tool_name, model);
                }
                *self.models.write().await = models;
                Ok(())
            })
            .await
    }

    pub async fn has_models(&self, server: &str) -> bool {
        self.models.read().await.contains_key(server)
    }
}

#[async_trait]
impl PricingConfigSource for SqlitePricingConfigSource {
    async fn resolve(&self, server_name: &str) -> Result<Option<PricingModel>, CostError> {
        Ok(self
            .models
            .read()
            .await
            .get(server_name)
            .and_then(|models| models.get(&None))
            .cloned())
    }

    async fn resolve_tool(
        &self,
        server_name: &str,
        tool_name: &str,
    ) -> Result<Option<PricingModel>, CostError> {
        Ok(self
            .models
            .read()
            .await
            .get(server_name)
            .and_then(|models| {
                models
                    .get(&Some(tool_name.to_owned()))
                    .or_else(|| models.get(&None))
            })
            .cloned())
    }
}

#[derive(Clone, Debug, Default)]
pub struct CostEventFilter {
    pub server_name: Option<String>,
    pub tool_name: Option<String>,
    pub status: Option<CallStatus>,
    pub from_timestamp: Option<i64>,
    pub to_timestamp: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct CostEventSelection {
    pub filter: CostEventFilter,
    pub trace_id: Option<String>,
}

impl From<CostEventFilter> for CostEventSelection {
    fn from(filter: CostEventFilter) -> Self {
        Self {
            filter,
            trace_id: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tenant {
    pub id: String,
    pub name: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    pub name: String,
    pub transport: String,
    pub command: Option<String>,
    pub args_json: Option<String>,
    pub url: Option<String>,
    pub pricing_model_id: Option<String>,
    pub enabled: bool,
}

struct CostEventRow {
    tool_call_id: String,
    tenant_id: String,
    trace_id: String,
    span_id: String,
    server_name: String,
    tool_name: String,
    caller_subject: String,
    caller_email: Option<String>,
    caller_role: Option<String>,
    pricing_model_json: Option<String>,
    cost_source: String,
    cost_micro_cents: i64,
    latency_ms: i64,
    status: String,
    timestamp: i64,
}

impl TryFrom<CostEventRow> for CostEvent {
    type Error = StorageError;

    fn try_from(row: CostEventRow) -> Result<Self, Self::Error> {
        Ok(Self {
            tool_call_id: row.tool_call_id,
            tenant_id: row.tenant_id,
            trace_id: Some(row.trace_id),
            span_id: Some(row.span_id),
            server_name: row.server_name,
            tool_name: row.tool_name,
            caller: CallerIdentity {
                subject: row.caller_subject,
                email: row.caller_email,
                role: row.caller_role,
            },
            pricing_model: row
                .pricing_model_json
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(storage_error)?,
            cost_source: match row.cost_source.as_str() {
                "annotation" => CostSource::Annotation,
                "pricing_model" => CostSource::PricingModel,
                _ => return Err(invalid("invalid cost source")),
            },
            cost_micro_cents: row.cost_micro_cents,
            latency_ms: u64::try_from(row.latency_ms).map_err(storage_error)?,
            status: match row.status.as_str() {
                "ok" => CallStatus::Ok,
                "error" => CallStatus::Error,
                "timeout" => CallStatus::Timeout,
                _ => return Err(invalid("invalid status")),
            },
            timestamp: row.timestamp,
        })
    }
}

pub(super) async fn get_cost_event(
    store: &SqliteStore,
    tool_call_id: &str,
) -> Result<Option<CostEvent>, StorageError> {
    sqlx::query_as!(CostEventRow, "SELECT tool_call_id, tenant_id, trace_id, span_id, server_name, tool_name, caller_subject, caller_email, caller_role, pricing_model_json, cost_source, cost_micro_cents, latency_ms, status, timestamp FROM cost_events WHERE tool_call_id = ?", tool_call_id)
        .fetch_optional(&store.pool).await.map_err(storage_error)?.map(CostEvent::try_from).transpose()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskCostSummary {
    pub caller_subject: String,
    pub task_id: String,
    pub calls: u64,
    pub cost_micro_cents: i128,
}

impl SqliteStore {
    pub async fn seed_pricing(
        &self,
        server: &str,
        tool: Option<&str>,
        model: &PricingModel,
        timestamp: i64,
    ) -> Result<(), StorageError> {
        self.metrics.observe(Operation::SeedPricing, async {
        if server.trim().is_empty() || tool.is_some_and(|tool| tool.trim().is_empty()) {
            return Err(invalid("server and tool names must not be empty"));
        }
        let valid = match model {
            PricingModel::Token {
                prompt_rate_per_million_micro_cents,
                completion_rate_per_million_micro_cents,
            } => {
                *prompt_rate_per_million_micro_cents >= 0
                    && *completion_rate_per_million_micro_cents >= 0
            }
            PricingModel::Fixed { cost_micro_cents } => *cost_micro_cents >= 0,
            PricingModel::Duration {
                rate_per_second_micro_cents,
            } => *rate_per_second_micro_cents >= 0,
        };
        if !valid {
            return Err(invalid("pricing rates must be non-negative"));
        }
        let model = serde_json::to_string(model).map_err(storage_error)?;
        let id = uuid::Uuid::new_v4().to_string();
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        sqlx::query!("INSERT INTO pricing_models (id, server_name, tool_name, model_json, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT DO UPDATE SET model_json = excluded.model_json, updated_at = excluded.updated_at", id, server, tool, model, timestamp, timestamp)
            .execute(&mut *tx).await.map_err(storage_error)?;
        if tool.is_none() {
            sqlx::query!("UPDATE server_config SET pricing_model_id = (SELECT id FROM pricing_models WHERE server_name = ? AND tool_name IS NULL) WHERE name = ?", server, server)
                .execute(&mut *tx).await.map_err(storage_error)?;
        }
        tx.commit().await.map_err(storage_error)?;
        Ok(())
        }).await
    }

    pub async fn list_cost_events(
        &self,
        tenant_id: &str,
        selection: impl Into<CostEventSelection>,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<CostEvent>, i64), StorageError> {
        self.metrics.observe(Operation::ListCostEvents, async {
        if limit < 0 || offset < 0 {
            return Err(invalid("limit and offset must be non-negative"));
        }
        let CostEventSelection { filter, trace_id } = selection.into();
        let status = filter.status.map(status_text);
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        let count = sqlx::query!("SELECT COUNT(*) AS \"count!: i64\" FROM cost_events WHERE tenant_id = ? AND (? IS NULL OR server_name = ?) AND (? IS NULL OR tool_name = ?) AND (? IS NULL OR status = ?) AND (? IS NULL OR timestamp >= ?) AND (? IS NULL OR timestamp <= ?) AND (? IS NULL OR trace_id = ?)", tenant_id, filter.server_name, filter.server_name, filter.tool_name, filter.tool_name, status, status, filter.from_timestamp, filter.from_timestamp, filter.to_timestamp, filter.to_timestamp, trace_id, trace_id)
            .fetch_one(&mut *tx).await.map_err(storage_error)?.count;
        let rows = sqlx::query_as!(CostEventRow, "SELECT tool_call_id, tenant_id, trace_id, span_id, server_name, tool_name, caller_subject, caller_email, caller_role, pricing_model_json, cost_source, cost_micro_cents, latency_ms, status, timestamp FROM cost_events WHERE tenant_id = ? AND (? IS NULL OR server_name = ?) AND (? IS NULL OR tool_name = ?) AND (? IS NULL OR status = ?) AND (? IS NULL OR timestamp >= ?) AND (? IS NULL OR timestamp <= ?) AND (? IS NULL OR trace_id = ?) ORDER BY timestamp DESC, id DESC LIMIT ? OFFSET ?", tenant_id, filter.server_name, filter.server_name, filter.tool_name, filter.tool_name, status, status, filter.from_timestamp, filter.from_timestamp, filter.to_timestamp, filter.to_timestamp, trace_id, trace_id, limit, offset)
            .fetch_all(&mut *tx).await.map_err(storage_error)?;
        tx.commit().await.map_err(storage_error)?;
        let events = rows
            .into_iter()
            .map(CostEvent::try_from)
            .collect::<Result<Vec<_>, StorageError>>()?;
        Ok((events, count))
        }).await
    }

    pub async fn cost_summary_by_server(
        &self,
        tenant_id: &str,
        from: i64,
        to: i64,
    ) -> Result<Vec<(String, i128)>, StorageError> {
        self.metrics.observe(Operation::CostSummaryByServer, async {
        let mut totals = BTreeMap::new();
        let mut rows = sqlx::query!("SELECT server_name, cost_micro_cents FROM cost_events WHERE tenant_id = ? AND timestamp BETWEEN ? AND ?", tenant_id, from, to)
            .fetch(&self.pool);
        while let Some(row) = rows.try_next().await.map_err(storage_error)? {
            accumulate_cost(
                totals.entry(row.server_name).or_default(),
                row.cost_micro_cents,
            )?;
        }
        Ok(totals.into_iter().collect())
        }).await
    }

    pub async fn cost_summary_by_tool(
        &self,
        tenant_id: &str,
        server_name: &str,
        from: i64,
        to: i64,
    ) -> Result<Vec<(String, i128)>, StorageError> {
        self.metrics.observe(Operation::CostSummaryByTool, async {
        let mut totals = BTreeMap::new();
        let mut rows = sqlx::query!("SELECT tool_name, cost_micro_cents FROM cost_events WHERE tenant_id = ? AND server_name = ? AND timestamp BETWEEN ? AND ?", tenant_id, server_name, from, to)
            .fetch(&self.pool);
        while let Some(row) = rows.try_next().await.map_err(storage_error)? {
            accumulate_cost(
                totals.entry(row.tool_name).or_default(),
                row.cost_micro_cents,
            )?;
        }
        Ok(totals.into_iter().collect())
        }).await
    }

    pub async fn cost_summary_by_caller(
        &self,
        tenant_id: &str,
        from: i64,
        to: i64,
    ) -> Result<Vec<(String, i128)>, StorageError> {
        self.metrics.observe(Operation::CostSummaryByCaller, async {
        let mut totals = BTreeMap::new();
        let mut rows = sqlx::query!("SELECT caller_subject, cost_micro_cents FROM cost_events WHERE tenant_id = ? AND timestamp BETWEEN ? AND ?", tenant_id, from, to)
            .fetch(&self.pool);
        while let Some(row) = rows.try_next().await.map_err(storage_error)? {
            accumulate_cost(
                totals.entry(row.caller_subject).or_default(),
                row.cost_micro_cents,
            )?;
        }
        Ok(totals.into_iter().collect())
        }).await
    }

    pub async fn cost_timeseries(
        &self,
        tenant_id: &str,
        from_ms: i64,
        to_ms: i64,
        bucket_ms: i64,
    ) -> Result<Vec<(i64, i64, i128)>, StorageError> {
        self.metrics.observe(Operation::CostTimeseries, async {
        if bucket_ms <= 0 || from_ms > to_ms {
            return Err(invalid(
                "cost timeseries requires a positive bucket and ordered range",
            ));
        }

        // SQLite SUM can overflow i64; stream matching rows into checked i128 bucket totals.
        let mut buckets = BTreeMap::<i64, (i64, i128)>::new();
        let mut rows = sqlx::query!("SELECT timestamp, cost_micro_cents FROM cost_events WHERE tenant_id = ? AND timestamp BETWEEN ? AND ?", tenant_id, from_ms, to_ms)
            .fetch(&self.pool);
        while let Some(row) = rows.try_next().await.map_err(storage_error)? {
            // Euclidean division floors negative epochs; widening prevents intermediate overflow.
            let width = i128::from(bucket_ms);
            let start = i128::from(row.timestamp).div_euclid(width) * width;
            let start = i64::try_from(start)
                .map_err(|_| invalid("cost timeseries bucket start exceeds i64 range"))?;
            let (count, total) = buckets.entry(start).or_default();
            *count = count
                .checked_add(1)
                .ok_or_else(|| invalid("cost timeseries count exceeds i64"))?;
            accumulate_cost(total, row.cost_micro_cents)?;
        }
        Ok(buckets
            .into_iter()
            .map(|(start, (count, total))| (start, count, total))
            .collect())
        }).await
    }

    pub async fn task_id_for_call(
        &self,
        tenant_id: &str,
        tool_call_id: &str,
    ) -> Result<Option<String>, StorageError> {
        self.metrics
            .observe(Operation::TaskIdForCall, async {
                Ok(sqlx::query_scalar!(
                    "SELECT task_id FROM cost_events WHERE tenant_id = ? AND tool_call_id = ?",
                    tenant_id,
                    tool_call_id
                )
                .fetch_optional(&self.pool)
                .await
                .map_err(storage_error)?
                .flatten())
            })
            .await
    }

    pub async fn cost_summary_by_task(
        &self,
        tenant_id: &str,
        from: i64,
        to: i64,
    ) -> Result<Vec<TaskCostSummary>, StorageError> {
        self.metrics.observe(Operation::CostSummaryByTask, async {
            let mut totals = BTreeMap::<(String, String), (u64, i128)>::new();
            let mut rows = sqlx::query!("SELECT caller_subject, task_id AS \"task_id!: String\", cost_micro_cents FROM cost_events WHERE tenant_id = ? AND timestamp BETWEEN ? AND ? AND task_id IS NOT NULL", tenant_id, from, to).fetch(&self.pool);
            while let Some(row) = rows.try_next().await.map_err(storage_error)? {
                let (count, total) = totals.entry((row.caller_subject, row.task_id)).or_default();
                *count = count.checked_add(1).ok_or_else(|| invalid("task call count exceeds u64"))?;
                accumulate_cost(total, row.cost_micro_cents)?;
            }
            Ok(totals.into_iter().map(|((caller_subject, task_id), (calls, cost_micro_cents))| TaskCostSummary {
                caller_subject, task_id, calls, cost_micro_cents,
            }).collect())
        }).await
    }

    pub async fn get_tenant(&self, id: &str) -> Result<Option<Tenant>, StorageError> {
        self.metrics
            .observe(Operation::GetTenant, async {
                sqlx::query_as!(
                    Tenant,
                    "SELECT id, name, created_at FROM tenants WHERE id = ?",
                    id
                )
                .fetch_optional(&self.pool)
                .await
                .map_err(storage_error)
            })
            .await
    }

    pub async fn register_server(&self, config: &ServerConfig) -> Result<(), StorageError> {
        self.metrics.observe(Operation::RegisterServer, async {
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        sqlx::query!("INSERT INTO server_config (name, transport, command, args_json, url, pricing_model_id, enabled) VALUES (?, ?, ?, ?, ?, (SELECT id FROM pricing_models WHERE server_name = ? AND tool_name IS NULL), ?) ON CONFLICT(name) DO UPDATE SET transport=excluded.transport, command=excluded.command, args_json=excluded.args_json, url=excluded.url, pricing_model_id=excluded.pricing_model_id, enabled=excluded.enabled",
            config.name, config.transport, config.command, config.args_json, config.url, config.name, config.enabled)
            .execute(&mut *tx).await.map_err(storage_error)?;
        tx.commit().await.map_err(storage_error)?;
        Ok(())
        }).await
    }

    pub async fn list_servers(&self) -> Result<Vec<ServerConfig>, StorageError> {
        self.metrics.observe(Operation::ListServers, async {
        sqlx::query_as!(ServerConfig, "SELECT name, transport, command, args_json, url, pricing_model_id, enabled AS \"enabled!: bool\" FROM server_config ORDER BY name").fetch_all(&self.pool).await.map_err(storage_error)
        }).await
    }
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    use crate::phase4_tests::event;
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
    use std::sync::{Arc, atomic::Ordering};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn locked_file_transaction_exercises_busy_retry() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let pool = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(file.path())
                    .journal_mode(SqliteJournalMode::Wal)
                    .foreign_keys(true)
                    .busy_timeout(Duration::ZERO),
            )
            .await
            .unwrap();
        crate::MIGRATOR.run(&pool).await.unwrap();
        let store = SqliteStore {
            pool,
            metrics: Arc::new(StorageMetrics::default()),
        };
        let mut lock = store.pool().begin().await.unwrap();
        sqlx::query!("INSERT INTO tenants VALUES ('lock','lock',0)")
            .execute(&mut *lock)
            .await
            .unwrap();
        let sink = Arc::new(SqliteCostSink::new(&store));
        let writer = {
            let sink = sink.clone();
            tokio::spawn(async move { sink.record(event(42)).await })
        };
        tokio::time::timeout(Duration::from_secs(2), async {
            while sink.retry_count.load(Ordering::SeqCst) == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        lock.commit().await.unwrap();
        writer.await.unwrap().unwrap();
        assert!(sink.retry_count.load(Ordering::SeqCst) >= 1);
        assert_eq!(
            store
                .list_cost_events("default", CostEventFilter::default(), 10, 0)
                .await
                .unwrap(),
            (vec![event(42)], 1)
        );
        store.close().await;
    }
}

#[cfg(test)]
mod timeseries_tests {
    use super::*;
    use crate::phase4_tests::event;

    #[tokio::test]
    async fn cost_timeseries_uses_epoch_buckets_and_exact_totals() {
        let store = SqliteStore::open_with_max(":memory:", 2).await.unwrap();
        let sink = SqliteCostSink::new(&store);
        for (index, (timestamp, cost)) in [
            (10_000, 400),
            (-1, 11),
            (0, i64::MAX),
            (9_999, i64::MAX),
            (9_000, 5),
            (-10_001, 13),
            (20_000, 1000),
            (-10_000, 7),
        ]
        .into_iter()
        .enumerate()
        {
            let mut value = event(index);
            value.timestamp = timestamp;
            value.cost_micro_cents = cost;
            value.pricing_model = Some(PricingModel::Fixed {
                cost_micro_cents: cost,
            });
            sink.record(value).await.unwrap();
        }

        let expected = vec![
            (-10_000, 2, 18),
            (0, 3, i128::from(i64::MAX) * 2 + 5),
            (10_000, 1, 400),
        ];
        assert_eq!(
            store
                .cost_timeseries("default", -10_000, 10_000, 10_000)
                .await
                .unwrap(),
            expected
        );
        assert!(
            store
                .cost_timeseries("unknown", -10_000, 10_000, 10_000)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .cost_timeseries("default", 10_001, 19_999, 10_000)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn cost_timeseries_rejects_invalid_ranges_and_unrepresentable_bucket_starts() {
        let store = SqliteStore::open_with_max(":memory:", 2).await.unwrap();
        let sink = SqliteCostSink::new(&store);
        let mut value = event(0);
        value.timestamp = i64::MIN;
        sink.record(value).await.unwrap();

        for (from, to, bucket) in [(1, 0, 1), (0, 1, 0), (0, 1, -1)] {
            assert!(
                store
                    .cost_timeseries("default", from, to, bucket)
                    .await
                    .is_err()
            );
        }
        assert!(
            store
                .cost_timeseries("default", i64::MIN, i64::MIN, 3)
                .await
                .is_err()
        );
        assert_eq!(
            store
                .cost_timeseries("default", i64::MIN, i64::MIN, 1)
                .await
                .unwrap(),
            [(i64::MIN, 1, 10)]
        );
    }
}

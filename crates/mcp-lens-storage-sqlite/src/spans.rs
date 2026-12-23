use crate::{SqliteStore, epoch_millis, observability::Operation, storage_error};
use mcp_lens_core::StorageError;
use opentelemetry::trace::Status;
use opentelemetry_sdk::{
    error::{OTelSdkError, OTelSdkResult},
    trace::{SpanData, SpanExporter},
};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpanRecord {
    pub tenant_id: String,
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: String,
    pub name: String,
    pub start_timestamp: i64,
    pub end_timestamp: i64,
    pub status: String,
    pub attributes_json: String,
}

impl SqliteStore {
    pub async fn recent_spans(
        &self,
        tenant_id: &str,
        limit: i64,
    ) -> Result<Vec<SpanRecord>, StorageError> {
        self.metrics.observe(Operation::RecentSpans, async {
        if limit < 0 {
            return Err(storage_error(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "limit must be non-negative",
            )));
        }
        sqlx::query_as!(SpanRecord, "SELECT tenant_id, trace_id, span_id, parent_span_id, name, start_timestamp, end_timestamp, status, attributes_json FROM spans WHERE tenant_id = ? ORDER BY end_timestamp DESC, span_id LIMIT ?", tenant_id, limit).fetch_all(&self.pool).await.map_err(storage_error)
        }).await
    }

    pub async fn span_by_trace_id(&self, trace_id: &str) -> Result<Vec<SpanRecord>, StorageError> {
        self.metrics.observe(Operation::SpanByTraceId, async {
        sqlx::query_as!(SpanRecord, "SELECT tenant_id, trace_id, span_id, parent_span_id, name, start_timestamp, end_timestamp, status, attributes_json FROM spans WHERE trace_id = ? ORDER BY start_timestamp, span_id", trace_id).fetch_all(&self.pool).await.map_err(storage_error)
        }).await
    }

    async fn record_spans(&self, spans: Vec<SpanData>) -> Result<(), StorageError> {
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        for span in spans {
            let trace_id = span.span_context.trace_id().to_string();
            let span_id = span.span_context.span_id().to_string();
            let parent_span_id = span.parent_span_id.to_string();
            let start = epoch_millis(span.start_time)?;
            let end = epoch_millis(span.end_time)?;
            let mut attributes = span
                .attributes
                .into_iter()
                .map(|attribute| {
                    let value = match attribute.value {
                        opentelemetry::Value::Bool(value) => serde_json::json!(value),
                        opentelemetry::Value::I64(value) => serde_json::json!(value),
                        opentelemetry::Value::F64(value) => serde_json::json!(value),
                        value => serde_json::json!(value.to_string()),
                    };
                    (attribute.key.to_string(), value)
                })
                .collect::<serde_json::Map<_, _>>();
            let status = match span.status {
                Status::Ok => "ok",
                Status::Unset => "unset",
                Status::Error { description } => {
                    attributes.insert(
                        "otel.status.description".into(),
                        serde_json::json!(description),
                    );
                    "error"
                }
            };
            let json = serde_json::to_string(&attributes).map_err(storage_error)?;
            let name = span.name.as_ref();
            sqlx::query!("INSERT INTO spans (tenant_id, trace_id, span_id, parent_span_id, name, start_timestamp, end_timestamp, status, attributes_json) VALUES ('default', ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (trace_id, span_id) DO NOTHING", trace_id, span_id, parent_span_id, name, start, end, status, json).execute(&mut *tx).await.map_err(storage_error)?;
        }
        tx.commit().await.map_err(storage_error)?;
        Ok(())
    }
}

#[derive(Debug)]
pub struct SqliteSpanExporter {
    store: SqliteStore,
    runtime: tokio::runtime::Handle,
}

impl SqliteSpanExporter {
    /// Construct inside a Tokio runtime; the gateway does so in its async main.
    pub fn new(store: &SqliteStore) -> Self {
        Self {
            store: store.clone(),
            runtime: tokio::runtime::Handle::current(),
        }
    }
}

impl SpanExporter for SqliteSpanExporter {
    async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
        self.store
            .metrics
            .observe(Operation::RecordSpans, async {
                let store = self.store.clone();
                self.runtime
                    .spawn(async move {
                        tokio::time::timeout(Duration::from_secs(10), store.record_spans(batch))
                            .await
                            .map_err(|_| OTelSdkError::Timeout(Duration::from_secs(10)))?
                            .map_err(|error| OTelSdkError::InternalFailure(error.to_string()))
                    })
                    .await
                    .map_err(|error| OTelSdkError::InternalFailure(error.to_string()))?
            })
            .await
    }
}

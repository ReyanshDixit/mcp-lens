pub mod cost;
mod http_transport;
pub mod operations;
pub mod pricing;
pub mod protocol;
pub mod trace_context;

use async_trait::async_trait;
use std::time::Duration;
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestSpan {
    pub method: String,
    pub status: u16,
    pub duration_micros: i64,
    pub cost_microusd: Option<i64>,
}

impl RequestSpan {
    pub fn finished(
        method: impl Into<String>,
        status: u16,
        elapsed: Duration,
        rate_microusd: Option<i64>,
    ) -> Self {
        let span = Self {
            method: method.into(),
            status,
            duration_micros: i64::try_from(elapsed.as_micros()).unwrap_or(i64::MAX),
            cost_microusd: rate_microusd.filter(|rate| *rate >= 0),
        };
        tracing::info!(
            method = %span.method,
            status = span.status,
            duration_micros = span.duration_micros,
            cost_microusd = ?span.cost_microusd,
            "MCP HTTP request completed"
        );
        span
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub requests: i64,
    pub http_errors: i64,
    pub attributed_requests: i64,
    pub cost_microusd: i128,
}

#[derive(Debug, Error)]
#[error("storage operation failed: {0}")]
pub struct StorageError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetricsSummary {
    pub total_calls: u64,
    pub total_cost_micro_cents: i128,
    pub p95_latency_ms: u64,
    pub failure_count: u64,
    pub timeout_count: u64,
}

#[async_trait]
pub trait SpanStore: Send + Sync {
    async fn record(&self, span: &RequestSpan) -> Result<(), StorageError>;
    async fn summary(&self) -> Result<Summary, StorageError>;
    async fn metrics_summary(
        &self,
        tenant_id: &str,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<MetricsSummary, StorageError>;
    async fn get_cost_event(
        &self,
        tool_call_id: &str,
    ) -> Result<Option<cost::CostEvent>, StorageError>;
}

pub fn compute_cost_microusd(units: u64, rate_microusd: u64) -> Option<i64> {
    units
        .checked_mul(rate_microusd)
        .and_then(|cost| i64::try_from(cost).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_cost_and_overflow() {
        assert_eq!(compute_cost_microusd(3, 125), Some(375));
        assert_eq!(compute_cost_microusd(0, 125), Some(0));
        assert_eq!(compute_cost_microusd(u64::MAX, 2), None);
        assert_eq!(compute_cost_microusd(i64::MAX as u64 + 1, 1), None);
    }

    #[test]
    fn unknown_cost_is_not_zero() {
        let span = RequestSpan::finished("POST", 200, Duration::from_millis(3), None);
        assert_eq!(span.duration_micros, 3000);
        assert_eq!(span.cost_microusd, None);
    }
}

use std::{
    fmt::Write,
    future::Future,
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Operation {
    RecordCostEvent,
    RefreshPricing,
    RecordRequestSpan,
    RequestSummary,
    MetricsSummary,
    GetCostEvent,
    SeedPricing,
    ListCostEvents,
    CostSummaryByServer,
    CostSummaryByTool,
    CostSummaryByCaller,
    CostTimeseries,
    GetTenant,
    RegisterServer,
    ListServers,
    RecentSpans,
    SpanByTraceId,
    RecordSpans,
    RetainBefore,
    TaskIdForCall,
    CostSummaryByTask,
}

const LABELS: [&str; 21] = [
    "record_cost_event",
    "refresh_pricing",
    "record_request_span",
    "request_summary",
    "metrics_summary",
    "get_cost_event",
    "seed_pricing",
    "list_cost_events",
    "cost_summary_by_server",
    "cost_summary_by_tool",
    "cost_summary_by_caller",
    "cost_timeseries",
    "get_tenant",
    "register_server",
    "list_servers",
    "recent_spans",
    "span_by_trace_id",
    "record_spans",
    "retain_before",
    "task_id_for_call",
    "cost_summary_by_task",
];

#[derive(Debug, Default)]
pub(crate) struct StorageMetrics {
    errors: [AtomicU64; LABELS.len()],
    retention_success: AtomicU64,
    retention_error: AtomicU64,
}

struct Outcome<'a> {
    counter: &'a AtomicU64,
    succeeded: bool,
}

fn increment(counter: &AtomicU64) {
    let _ = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
        Some(count.saturating_add(1))
    });
}

impl Drop for Outcome<'_> {
    fn drop(&mut self) {
        if !self.succeeded {
            increment(self.counter);
        }
    }
}

impl StorageMetrics {
    pub(crate) async fn observe<T, E>(
        &self,
        operation: Operation,
        action: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        // The guard also records cancellation when an external timeout drops the storage future.
        let mut outcome = Outcome {
            counter: &self.errors[operation as usize],
            succeeded: false,
        };
        let result = action.await;
        outcome.succeeded = result.is_ok();
        result
    }

    pub(crate) fn record_retention_run(&self, success: bool) {
        increment(if success {
            &self.retention_success
        } else {
            &self.retention_error
        });
    }

    pub(crate) fn prometheus(&self) -> String {
        let mut text = String::from("# TYPE mcp_lens_storage_errors_total counter\n");
        for (label, counter) in LABELS.iter().zip(self.errors.iter()) {
            let _ = writeln!(
                text,
                "mcp_lens_storage_errors_total{{operation=\"{label}\"}} {}",
                counter.load(Ordering::Relaxed)
            );
        }
        text.push_str("# TYPE mcp_lens_retention_runs_total counter\n");
        for (label, counter) in [
            ("success", &self.retention_success),
            ("error", &self.retention_error),
        ] {
            let _ = writeln!(
                text,
                "mcp_lens_retention_runs_total{{status=\"{label}\"}} {}",
                counter.load(Ordering::Relaxed)
            );
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, poll_fn};

    #[tokio::test]
    async fn terminal_failure_and_retention_counters_never_count_successful_operations_as_errors() {
        let metrics = StorageMetrics::default();
        assert_eq!(
            metrics
                .observe(Operation::SeedPricing, async { Ok::<_, ()>(7) })
                .await,
            Ok(7)
        );
        assert_eq!(
            metrics
                .observe(Operation::SeedPricing, async { Err::<(), _>("failure") })
                .await,
            Err("failure")
        );
        {
            let mut future =
                Box::pin(metrics.observe(Operation::RecordCostEvent, pending::<Result<(), ()>>()));
            poll_fn(|context| {
                assert!(future.as_mut().poll(context).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
        }
        metrics.record_retention_run(true);
        metrics.record_retention_run(false);
        metrics.record_retention_run(false);
        let text = metrics.prometheus();
        for expected in [
            "mcp_lens_storage_errors_total{operation=\"seed_pricing\"} 1",
            "mcp_lens_storage_errors_total{operation=\"record_cost_event\"} 1",
            "mcp_lens_retention_runs_total{status=\"success\"} 1",
            "mcp_lens_retention_runs_total{status=\"error\"} 2",
        ] {
            assert!(text.lines().any(|line| line == expected), "{text}");
        }
    }
}

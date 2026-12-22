use super::*;
use mcp_lens_core::cost::{CallStatus, CostSink};

#[tokio::test]
async fn aggregated_metrics_use_exact_range_percentile_and_unique_lookup() {
    let store = SqliteStore::open(":memory:").await.unwrap();
    let sink = SqliteCostSink::new(&store);
    let start = 1_700_000_000_000_i64;
    assert_eq!(
        store
            .metrics_summary("default", start, start + 100)
            .await
            .unwrap(),
        MetricsSummary::default()
    );
    for i in 0..21 {
        let mut event = crate::phase4_tests::event(i);
        event.timestamp = start + i as i64;
        event.latency_ms = i as u64 + 1;
        event.status = match i {
            0 => CallStatus::Error,
            1 => CallStatus::Timeout,
            _ => CallStatus::Ok,
        };
        sink.record(event.clone()).await.unwrap();
        assert_eq!(
            store.get_cost_event(&event.tool_call_id).await.unwrap(),
            Some(event)
        );
    }
    assert_eq!(store.get_cost_event("missing").await.unwrap(), None);
    assert_eq!(
        store
            .metrics_summary("default", start, start + 19)
            .await
            .unwrap(),
        MetricsSummary {
            total_calls: 20,
            total_cost_micro_cents: 200,
            p95_latency_ms: 20,
            failure_count: 2,
            timeout_count: 1
        }
    );
    assert_eq!(
        store
            .metrics_summary("default", start, start + 20)
            .await
            .unwrap()
            .p95_latency_ms,
        20
    );
    assert_eq!(
        store
            .metrics_summary("other", start, start + 20)
            .await
            .unwrap(),
        MetricsSummary::default()
    );
}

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

#[tokio::test]
async fn monetary_aggregates_preserve_exact_totals_above_i64_max() {
    let store = SqliteStore::open(":memory:").await.unwrap();
    let sink = SqliteCostSink::new(&store);
    let start = 1_700_000_000_000_i64;
    let expected = 18_446_744_073_833_008_403_i128;
    for (index, amount) in [i64::MAX, i64::MAX, 123_456_789].into_iter().enumerate() {
        let mut event = crate::phase4_tests::event(index);
        event.timestamp = start + index as i64;
        event.cost_micro_cents = amount;
        event.pricing_model = Some(mcp_lens_core::pricing::PricingModel::Fixed {
            cost_micro_cents: amount,
        });
        sink.record(event).await.unwrap();
        store
            .record(&RequestSpan::finished(
                "POST",
                if index == 2 { 500 } else { 200 },
                Duration::from_millis(1),
                Some(amount),
            ))
            .await
            .unwrap();
    }
    assert_eq!(
        store
            .metrics_summary("default", start, start + 2)
            .await
            .unwrap(),
        MetricsSummary {
            total_calls: 3,
            total_cost_micro_cents: expected,
            p95_latency_ms: 12,
            failure_count: 0,
            timeout_count: 0,
        }
    );
    assert_eq!(
        store
            .cost_summary_by_server("default", start, start + 2)
            .await
            .unwrap(),
        [("first".into(), expected)]
    );
    assert_eq!(
        store
            .cost_summary_by_tool("default", "first", start, start + 2)
            .await
            .unwrap(),
        [("echo".into(), expected)]
    );
    assert_eq!(
        store
            .cost_summary_by_caller("default", start, start + 2)
            .await
            .unwrap(),
        [("alice".into(), expected)]
    );
    assert_eq!(
        store.summary().await.unwrap(),
        Summary {
            requests: 3,
            http_errors: 1,
            attributed_requests: 3,
            cost_microusd: expected,
        }
    );
    assert_eq!(
        store
            .metrics_summary("default", start, start + 1)
            .await
            .unwrap()
            .total_cost_micro_cents,
        2 * i128::from(i64::MAX)
    );
    assert_eq!(
        store
            .metrics_summary("other", start, start + 2)
            .await
            .unwrap(),
        MetricsSummary::default()
    );
}

#[tokio::test]
async fn task_totals_preserve_exact_wide_costs_and_exclude_untagged_calls() {
    use mcp_lens_core::{cost::TaskId, pricing::PricingModel};
    let store = SqliteStore::open_with_max(":memory:", 2).await.unwrap();
    let sink = SqliteCostSink::new(&store);
    let task = TaskId::parse("request-7").unwrap();
    for index in 0..3 {
        let mut event = crate::phase4_tests::event(index);
        event.cost_micro_cents = i64::MAX;
        event.pricing_model = Some(PricingModel::Fixed {
            cost_micro_cents: i64::MAX,
        });
        sink.record_with_task_id(event, (index < 2).then_some(&task))
            .await
            .unwrap();
    }
    let rows = store
        .cost_summary_by_task("default", i64::MIN, i64::MAX)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].caller_subject, "alice");
    assert_eq!(rows[0].task_id, "request-7");
    assert_eq!(rows[0].calls, 2);
    assert_eq!(rows[0].cost_micro_cents, 2 * i128::from(i64::MAX));
    assert!(
        store
            .cost_summary_by_task("other", i64::MIN, i64::MAX)
            .await
            .unwrap()
            .is_empty()
    );
}

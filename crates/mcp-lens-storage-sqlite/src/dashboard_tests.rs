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

#[tokio::test]
async fn bounded_cost_breakdowns_keep_exact_totals_and_stable_ties() {
    use mcp_lens_core::cost::TaskId;
    let store = SqliteStore::open(":memory:").await.unwrap();
    let sink = SqliteCostSink::new(&store);
    let start = 1_700_000_000_000_i64;
    let wide = i128::from(i64::MAX) * 2;
    for index in 0..105 {
        let mut event = crate::phase4_tests::event(index);
        event.timestamp = start + (index % 2) as i64;
        event.caller.subject = format!("caller-{index:03}");
        event.cost_micro_cents = 1;
        sink.record_with_task_id(event, TaskId::parse("task-1").as_ref())
            .await
            .unwrap();
    }
    for (index, (caller, amount)) in [
        ("z-wide", i64::MAX),
        ("z-wide", i64::MAX),
        ("a-wide", i64::MAX),
        ("a-wide", i64::MAX - 1),
        ("b-wide", i64::MAX),
        ("b-wide", i64::MAX),
    ]
    .into_iter()
    .enumerate()
    {
        let mut event = crate::phase4_tests::event(105 + index);
        event.timestamp = start;
        event.caller.subject = caller.into();
        event.cost_micro_cents = amount;
        sink.record_with_task_id(event, TaskId::parse("task-1").as_ref())
            .await
            .unwrap();
    }
    let mut historical = crate::phase4_tests::event(111);
    historical.timestamp = start;
    historical.caller.subject = "s".repeat(65_536);
    historical.cost_micro_cents = 20;
    sink.record_with_task_id(historical, TaskId::parse("task-1").as_ref())
        .await
        .unwrap();
    let mut untagged = crate::phase4_tests::event(112);
    untagged.timestamp = start;
    untagged.caller.subject = "untagged".into();
    untagged.cost_micro_cents = 9;
    sink.record(untagged).await.unwrap();
    let mut invalid_task = crate::phase4_tests::event(113);
    invalid_task.timestamp = start;
    invalid_task.caller.subject = "valid-subject".into();
    invalid_task.cost_micro_cents = 7;
    sink.record_with_task_id(invalid_task, TaskId::parse("task-1").as_ref())
        .await
        .unwrap();
    sqlx::query("UPDATE cost_events SET task_id = ? WHERE tool_call_id = 'call-113'")
        .bind("t".repeat(65_536))
        .execute(&store.pool)
        .await
        .unwrap();
    let mut outside = crate::phase4_tests::event(114);
    outside.timestamp = start - 1;
    outside.caller.subject = "outside".into();
    sink.record(outside).await.unwrap();
    sqlx::query("INSERT INTO tenants(id,name,created_at) VALUES('other','other',0)")
        .execute(&store.pool)
        .await
        .unwrap();
    let mut other = crate::phase4_tests::event(115);
    other.timestamp = start;
    other.tenant_id = "other".into();
    sink.record_with_task_id(other, TaskId::parse("task-1").as_ref())
        .await
        .unwrap();

    let callers = store
        .top_cost_summary_by_caller("default", start, start + 1)
        .await
        .unwrap();
    assert_eq!(callers.rows.len(), 100);
    assert_eq!(callers.matched_groups, 111);
    assert_eq!(callers.excluded_invalid_groups, 1);
    assert_eq!(
        callers.total_cost_micro_cents,
        3 * wide - 1 + 105 + 20 + 9 + 7
    );
    assert_eq!(
        callers.rows[..5],
        [
            ("b-wide".into(), wide),
            ("z-wide".into(), wide),
            ("a-wide".into(), wide - 1),
            ("untagged".into(), 9),
            ("valid-subject".into(), 7),
        ]
    );
    assert_eq!(callers.rows.last().unwrap().0, "caller-094");
    let tasks = store
        .top_cost_summary_by_task("default", start, start + 1)
        .await
        .unwrap();
    assert_eq!(tasks.rows.len(), 100);
    assert_eq!(tasks.matched_groups, 110);
    assert_eq!(tasks.excluded_invalid_groups, 2);
    assert_eq!(tasks.total_cost_micro_cents, 3 * wide - 1 + 105 + 20 + 7);
    assert_eq!(tasks.rows[0].caller_subject, "b-wide");
    assert_eq!(tasks.rows[1].caller_subject, "z-wide");
    assert_eq!(tasks.rows[2].cost_micro_cents, wide - 1);
    assert_eq!(tasks.rows[0].calls, 2);
    assert_eq!(tasks.rows.last().unwrap().caller_subject, "caller-096");

    let all = store
        .cost_summary_by_caller("default", start, start + 1)
        .await
        .unwrap();
    assert_eq!(all.len(), 111);
    assert_eq!(
        all.iter().map(|(_, cost)| cost).sum::<i128>(),
        callers.total_cost_micro_cents
    );
    assert!(all.windows(2).all(|pair| pair[0].0 < pair[1].0));
    let all = store
        .cost_summary_by_task("default", start, start + 1)
        .await
        .unwrap();
    assert_eq!(all.len(), 110);
    assert_eq!(
        all.iter().map(|row| row.cost_micro_cents).sum::<i128>(),
        tasks.total_cost_micro_cents
    );
    assert_eq!(
        store
            .top_cost_summary_by_task("other", start, start + 1)
            .await
            .unwrap()
            .matched_groups,
        1
    );
    let empty = store
        .top_cost_summary_by_caller("default", start + 2, start + 3)
        .await
        .unwrap();
    assert_eq!(
        empty,
        CostBreakdown {
            rows: Vec::new(),
            matched_groups: 0,
            excluded_invalid_groups: 0,
            total_cost_micro_cents: 0
        }
    );
}

#[tokio::test]
async fn bounded_cost_totals_survive_when_every_legacy_group_is_invalid() {
    use mcp_lens_core::cost::TaskId;
    let store = SqliteStore::open(":memory:").await.unwrap();
    let sink = SqliteCostSink::new(&store);
    for (index, subject) in ["abc def", "é", "nul\0hidden", ""].into_iter().enumerate() {
        let mut event = crate::phase4_tests::event(index);
        event.caller.subject = subject.into();
        event.cost_micro_cents = i64::MAX;
        sink.record_with_task_id(event, TaskId::parse("task:1").as_ref())
            .await
            .unwrap();
    }
    let caller = store
        .top_cost_summary_by_caller("default", i64::MIN, i64::MAX)
        .await
        .unwrap();
    assert!(caller.rows.is_empty());
    assert_eq!(caller.matched_groups, 4);
    assert_eq!(caller.excluded_invalid_groups, 4);
    assert_eq!(caller.total_cost_micro_cents, 4 * i128::from(i64::MAX));
    let task = store
        .top_cost_summary_by_task("default", i64::MIN, i64::MAX)
        .await
        .unwrap();
    assert!(task.rows.is_empty());
    assert_eq!(task.matched_groups, 4);
    assert_eq!(task.excluded_invalid_groups, 4);
    assert_eq!(task.total_cost_micro_cents, caller.total_cost_micro_cents);
}

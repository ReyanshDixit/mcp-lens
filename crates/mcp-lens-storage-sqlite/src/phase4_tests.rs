use super::*;
use mcp_lens_core::{
    cost::{CallStatus, CallerIdentity, CostEvent, CostSink, PricingConfigSource},
    pricing::{CostSource, PricingModel},
};
use opentelemetry::trace::{Span, TraceContextExt, Tracer, TracerProvider};
use opentelemetry_sdk::trace::SdkTracerProvider;
use sqlx::Row;
use std::{collections::HashSet, sync::Arc};

const NOW: i64 = 1_700_000_000_000;
const DAY: i64 = 86_400_000;

pub(crate) fn event(index: usize) -> CostEvent {
    CostEvent {
        tool_call_id: format!("call-{index}"),
        trace_id: Some("0af7651916cd43dd8448eb211c80319c".into()),
        span_id: Some(format!("{:016x}", index + 1)),
        server_name: "first".into(),
        tool_name: "echo".into(),
        caller: CallerIdentity {
            subject: "alice".into(),
            email: Some("alice@example.test".into()),
            role: Some("reader".into()),
        },
        pricing_model: Some(PricingModel::Fixed {
            cost_micro_cents: 10,
        }),
        cost_source: CostSource::PricingModel,
        cost_micro_cents: 10,
        timestamp: NOW,
        latency_ms: 12,
        status: CallStatus::Ok,
        tenant_id: "default".into(),
    }
}

async fn memory() -> SqliteStore {
    SqliteStore::open_with_max(":memory:", 8).await.unwrap()
}

#[tokio::test]
async fn migrations_are_idempotent_and_default_tenant_exists() {
    let store = memory().await;
    let before: Vec<String> =
        sqlx::query("SELECT name FROM sqlite_schema WHERE type IN ('table','index') ORDER BY name")
            .fetch_all(store.pool())
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.try_get("name").unwrap())
            .collect();
    for name in [
        "_sqlx_migrations",
        "request_spans",
        "tenants",
        "cost_events",
        "spans",
        "pricing_models",
        "server_config",
        "cost_events_tenant_timestamp",
        "cost_events_server_tool",
        "cost_events_trace_span",
        "pricing_models_server_default",
        "spans_tenant_timestamp",
    ] {
        assert!(before.contains(&name.to_string()), "missing {name}");
    }
    assert_eq!(
        store.get_tenant("default").await.unwrap(),
        Some(Tenant {
            id: "default".into(),
            name: "default".into(),
            created_at: 0
        })
    );
    assert_eq!(
        sqlx::query_scalar!("SELECT COUNT(*) AS \"count!: i64\" FROM tenants")
            .fetch_one(store.pool())
            .await
            .unwrap(),
        1
    );
    let migrations = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(store.pool())
            .await
            .unwrap()
    };
    assert_eq!(migrations().await, 3);
    MIGRATOR.run(store.pool()).await.unwrap();
    assert_eq!(migrations().await, 3);
    assert_eq!(
        sqlx::query_scalar!("SELECT COUNT(*) AS \"count!: i64\" FROM tenants")
            .fetch_one(store.pool())
            .await
            .unwrap(),
        1
    );
    assert!(store.list_servers().await.unwrap().is_empty());
    let mut first = store.pool().acquire().await.unwrap();
    let mut second = store.pool().acquire().await.unwrap();
    for conn in [&mut first, &mut second] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA foreign_keys")
                .fetch_one(&mut **conn)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA busy_timeout")
                .fetch_one(&mut **conn)
                .await
                .unwrap(),
            5000
        );
        assert_eq!(
            sqlx::query_scalar!("SELECT COUNT(*) AS \"count!: i64\" FROM tenants")
                .fetch_one(&mut **conn)
                .await
                .unwrap(),
            1
        );
    }
}

#[tokio::test]
async fn cost_round_trip_and_foreign_key() {
    let store = memory().await;
    let sink = SqliteCostSink::new(&store);
    let mut annotated = event(1);
    annotated.pricing_model = None;
    annotated.cost_source = CostSource::Annotation;
    annotated.timestamp += 1;
    sink.record(event(0)).await.unwrap();
    sink.record(annotated.clone()).await.unwrap();
    assert_eq!(
        store
            .list_cost_events("default", CostEventFilter::default(), 10, 0)
            .await
            .unwrap(),
        (vec![annotated, event(0)], 2)
    );
    let rows = sqlx::query!("SELECT id, pricing_model_json FROM cost_events ORDER BY timestamp")
        .fetch_all(store.pool())
        .await
        .unwrap();
    assert_eq!(
        uuid::Uuid::parse_str(&rows[0].id)
            .unwrap()
            .get_version_num(),
        4
    );
    assert_eq!(
        serde_json::from_str::<PricingModel>(rows[0].pricing_model_json.as_deref().unwrap())
            .unwrap(),
        event(0).pricing_model.unwrap()
    );
    assert_eq!(rows[1].pricing_model_json, None);
    let mut missing = event(3);
    missing.tenant_id = "missing".into();
    assert!(sink.record(missing).await.is_err());
    assert!(sink.record(event(0)).await.is_err());
}

#[tokio::test]
async fn pricing_cache_round_trip_refresh_and_override() {
    let store = memory().await;
    let fixed = PricingModel::Fixed {
        cost_micro_cents: 1,
    };
    let token = PricingModel::Token {
        prompt_rate_per_million_micro_cents: 2,
        completion_rate_per_million_micro_cents: 3,
    };
    let duration = PricingModel::Duration {
        rate_per_second_micro_cents: 4,
    };
    for (server, tool, model) in [
        ("one", None, &fixed),
        ("two", None, &token),
        ("one", Some("special"), &duration),
    ] {
        store.seed_pricing(server, tool, model, NOW).await.unwrap();
    }
    let source = SqlitePricingConfigSource::load(&store).await.unwrap();
    assert_eq!(source.resolve("one").await.unwrap(), Some(fixed.clone()));
    assert_eq!(source.resolve("two").await.unwrap(), Some(token));
    assert_eq!(
        source.resolve_tool("one", "special").await.unwrap(),
        Some(duration.clone())
    );
    assert_eq!(
        source.resolve_tool("one", "other").await.unwrap(),
        Some(fixed.clone())
    );
    assert_eq!(source.resolve("missing").await.unwrap(), None);
    store
        .seed_pricing("one", None, &duration, NOW + 1)
        .await
        .unwrap();
    assert_eq!(source.resolve("one").await.unwrap(), Some(fixed));
    source.refresh().await.unwrap();
    assert_eq!(source.resolve("one").await.unwrap(), Some(duration));
    assert_eq!(
        sqlx::query_scalar!("SELECT COUNT(*) AS \"count!: i64\" FROM pricing_models")
            .fetch_one(store.pool())
            .await
            .unwrap(),
        3
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ten_concurrent_writers_persist_thousand_unique_events() {
    let store = memory().await;
    let sink = Arc::new(SqliteCostSink::new(&store));
    let barrier = Arc::new(tokio::sync::Barrier::new(10));
    let mut writers = tokio::task::JoinSet::new();
    for task in 0..10 {
        let sink = sink.clone();
        let barrier = barrier.clone();
        writers.spawn(async move {
            barrier.wait().await;
            for index in 0..100 {
                sink.record(event(task * 100 + index)).await.unwrap();
            }
        });
    }
    while let Some(result) = writers.join_next().await {
        result.unwrap();
    }
    let (events, total) = store
        .list_cost_events("default", CostEventFilter::default(), 1000, 0)
        .await
        .unwrap();
    assert_eq!(total, 1000);
    assert_eq!(events.len(), 1000);
    assert_eq!(
        events
            .iter()
            .map(|event| &event.tool_call_id)
            .collect::<HashSet<_>>()
            .len(),
        1000
    );
}

#[tokio::test]
async fn filters_pagination_and_summaries() {
    let store = memory().await;
    let sink = SqliteCostSink::new(&store);
    let mut b = event(1);
    b.tool_name = "search".into();
    b.status = CallStatus::Error;
    b.cost_micro_cents = 20;
    b.timestamp += 1;
    let mut c = event(2);
    c.server_name = "second".into();
    c.caller.subject = "bob".into();
    c.status = CallStatus::Timeout;
    c.cost_micro_cents = 30;
    c.timestamp += 2;
    for row in [event(0), b.clone(), c.clone()] {
        sink.record(row).await.unwrap();
    }
    let cases = [
        (
            CostEventFilter {
                server_name: Some("first".into()),
                ..Default::default()
            },
            vec![b.clone(), event(0)],
        ),
        (
            CostEventFilter {
                tool_name: Some("echo".into()),
                ..Default::default()
            },
            vec![c.clone(), event(0)],
        ),
        (
            CostEventFilter {
                status: Some(CallStatus::Error),
                ..Default::default()
            },
            vec![b.clone()],
        ),
        (
            CostEventFilter {
                from_timestamp: Some(NOW + 1),
                ..Default::default()
            },
            vec![c.clone(), b.clone()],
        ),
        (
            CostEventFilter {
                to_timestamp: Some(NOW + 1),
                ..Default::default()
            },
            vec![b.clone(), event(0)],
        ),
        (
            CostEventFilter {
                server_name: Some("first".into()),
                tool_name: Some("search".into()),
                status: Some(CallStatus::Error),
                from_timestamp: Some(NOW + 1),
                to_timestamp: Some(NOW + 1),
            },
            vec![b.clone()],
        ),
    ];
    for (filter, rows) in cases {
        let count = rows.len() as i64;
        assert_eq!(
            store
                .list_cost_events("default", filter, 10, 0)
                .await
                .unwrap(),
            (rows, count)
        );
    }
    for mask in 0..32 {
        let filter = CostEventFilter {
            server_name: (mask & 1 != 0).then(|| "first".into()),
            tool_name: (mask & 2 != 0).then(|| "search".into()),
            status: (mask & 4 != 0).then_some(CallStatus::Error),
            from_timestamp: (mask & 8 != 0).then_some(NOW + 1),
            to_timestamp: (mask & 16 != 0).then_some(NOW + 1),
        };
        let expected = [c.clone(), b.clone(), event(0)]
            .into_iter()
            .filter(|event| {
                filter
                    .server_name
                    .as_ref()
                    .is_none_or(|server| server == &event.server_name)
                    && filter
                        .tool_name
                        .as_ref()
                        .is_none_or(|tool| tool == &event.tool_name)
                    && filter.status.is_none_or(|status| status == event.status)
                    && filter
                        .from_timestamp
                        .is_none_or(|from| from <= event.timestamp)
                    && filter.to_timestamp.is_none_or(|to| event.timestamp <= to)
            })
            .collect::<Vec<_>>();
        let count = expected.len() as i64;
        assert_eq!(
            store
                .list_cost_events("default", filter, 10, 0)
                .await
                .unwrap(),
            (expected, count),
            "mask {mask}"
        );
    }
    assert_eq!(
        store
            .list_cost_events("default", CostEventFilter::default(), 1, 1)
            .await
            .unwrap(),
        (vec![b], 3)
    );
    assert_eq!(
        store
            .list_cost_events("other", CostEventFilter::default(), 10, 0)
            .await
            .unwrap(),
        (vec![], 0)
    );
    assert_eq!(
        store
            .cost_summary_by_server("default", NOW, NOW + 2)
            .await
            .unwrap(),
        vec![("first".into(), 30), ("second".into(), 30)]
    );
    assert_eq!(
        store
            .cost_summary_by_tool("default", "first", NOW, NOW + 2)
            .await
            .unwrap(),
        vec![("echo".into(), 10), ("search".into(), 20)]
    );
    assert_eq!(
        store
            .cost_summary_by_caller("default", NOW, NOW + 2)
            .await
            .unwrap(),
        vec![("alice".into(), 30), ("bob".into(), 30)]
    );
    assert_eq!(
        store
            .cost_summary_by_server("default", NOW + 2, NOW + 2)
            .await
            .unwrap(),
        vec![("second".into(), 30)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn span_hierarchy_and_recent_query() {
    let store = memory().await;
    let provider = SdkTracerProvider::builder()
        .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
        .with_batch_exporter(SqliteSpanExporter::new(&store))
        .build();
    let tracer = provider.tracer("storage-test");
    let timestamp = UNIX_EPOCH + Duration::from_millis(NOW as u64);
    let root = tracer
        .span_builder("root")
        .with_start_time(timestamp)
        .start(&tracer);
    let trace_id = root.span_context().trace_id().to_string();
    let root_id = root.span_context().span_id().to_string();
    let cx = opentelemetry::Context::current_with_span(root);
    let mut child = tracer
        .span_builder("child")
        .with_start_time(timestamp + Duration::from_millis(1))
        .start_with_context(&tracer, &cx);
    let child_id = child.span_context().span_id().to_string();
    child.end_with_timestamp(timestamp + Duration::from_millis(2));
    cx.span()
        .end_with_timestamp(timestamp + Duration::from_millis(3));
    tokio::task::spawn_blocking(move || provider.shutdown())
        .await
        .unwrap()
        .unwrap();
    let rows = store.span_by_trace_id(&trace_id).await.unwrap();
    assert_eq!(
        rows.len(),
        2,
        "trace={trace_id}, recent={:?}",
        store.recent_spans("default", 10).await.unwrap()
    );
    assert_eq!(rows[0].span_id, root_id);
    assert_eq!(rows[1].span_id, child_id);
    assert_eq!(rows[1].parent_span_id, root_id);
    assert_eq!(rows[1].start_timestamp, NOW + 1);
    assert_eq!(
        store.recent_spans("default", 1).await.unwrap(),
        vec![rows[0].clone()]
    );
}

#[tokio::test]
async fn retention_batches_cost_events_and_spans() {
    let store = memory().await;
    let old = NOW - 60 * DAY;
    let young = NOW - 10 * DAY;
    let mut tx = store.pool().begin().await.unwrap();
    sqlx::query!("WITH RECURSIVE n(value) AS (SELECT 1 UNION ALL SELECT value+1 FROM n WHERE value < 10001) INSERT INTO cost_events (id,tenant_id,tool_call_id,trace_id,span_id,server_name,tool_name,caller_subject,cost_source,cost_micro_cents,latency_ms,status,timestamp) SELECT 'old-'||value,'default','old-'||value,'trace','span','first','echo','alice','annotation',1,0,'ok',? FROM n", old).execute(&mut *tx).await.unwrap();
    sqlx::query!("WITH RECURSIVE n(value) AS (SELECT 1 UNION ALL SELECT value+1 FROM n WHERE value < 10001) INSERT INTO spans (tenant_id,trace_id,span_id,parent_span_id,name,start_timestamp,end_timestamp,status,attributes_json) SELECT 'default','old',CAST(value AS TEXT),'0','span',?,?,'ok','{}' FROM n", old, old).execute(&mut *tx).await.unwrap();
    sqlx::query!(
        "INSERT INTO spans VALUES ('default','young','1','0','span',?,?,'ok','{}')",
        young,
        young
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut fresh = event(0);
    fresh.timestamp = young;
    SqliteCostSink::new(&store)
        .record(fresh.clone())
        .await
        .unwrap();
    let result = store.retain_before(NOW - 30 * DAY).await.unwrap();
    assert_eq!(
        result,
        RetentionResult {
            cost_events: 10001,
            spans: 10001,
            request_spans: 0,
            batches: 4
        }
    );
    assert_eq!(
        store
            .list_cost_events("default", CostEventFilter::default(), 10, 0)
            .await
            .unwrap(),
        (vec![fresh], 1)
    );
    assert_eq!(store.recent_spans("default", 10).await.unwrap().len(), 1);
    assert_eq!(store.span_by_trace_id("old").await.unwrap().len(), 0);
}

#[tokio::test]
async fn migrates_original_file_without_losing_http_spans() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(file.path()))
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(include_str!("../migrations/0001_request_spans.sql"))
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query!("INSERT INTO request_spans (method,status,duration_micros,cost_microusd) VALUES ('POST',200,42,17)").execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    pool.close().await;
    let store = SqliteStore::open_with_max(file.path(), 8).await.unwrap();
    assert_eq!(
        store.summary().await.unwrap(),
        Summary {
            requests: 1,
            http_errors: 0,
            attributed_requests: 1,
            cost_microusd: 17
        }
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("PRAGMA journal_mode")
            .fetch_one(store.pool())
            .await
            .unwrap(),
        "wal"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("PRAGMA synchronous")
            .fetch_one(store.pool())
            .await
            .unwrap(),
        1
    );
    assert!(store.get_tenant("default").await.unwrap().is_some());
    store.close().await;
}

#[tokio::test]
async fn pricing_seed_rejects_negative_rates_without_overwriting_existing_model() {
    let store = SqliteStore::open(":memory:").await.unwrap();
    let model = PricingModel::Fixed {
        cost_micro_cents: 1,
    };
    store
        .seed_pricing("fixture", None, &model, NOW)
        .await
        .unwrap();
    for invalid in [
        PricingModel::Token {
            prompt_rate_per_million_micro_cents: -1,
            completion_rate_per_million_micro_cents: 1,
        },
        PricingModel::Token {
            prompt_rate_per_million_micro_cents: 1,
            completion_rate_per_million_micro_cents: -1,
        },
        PricingModel::Fixed {
            cost_micro_cents: -1,
        },
        PricingModel::Duration {
            rate_per_second_micro_cents: -1,
        },
    ] {
        let error = store
            .seed_pricing("fixture", None, &invalid, NOW + 1)
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("pricing rates must be non-negative")
        );
    }
    let cached = SqlitePricingConfigSource::load(&store).await.unwrap();
    assert_eq!(cached.resolve("fixture").await.unwrap(), Some(model));
}

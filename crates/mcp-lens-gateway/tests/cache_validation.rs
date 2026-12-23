use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use mcp_lens_core::{
    cost::{CostAttributor, PricingConfigSource},
    pricing::PricingModel,
    protocol::{BrokerConfig, Downstream, streamable_http},
};
use mcp_lens_storage_sqlite::{
    CostEventFilter, SqliteCostSink, SqlitePricingConfigSource, SqliteStore,
};
use opentelemetry::trace::TracerProvider;
use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

fn fixed(cost_micro_cents: i64) -> PricingModel {
    PricingModel::Fixed { cost_micro_cents }
}

async fn rpc(app: &Router, session: Option<&str>, payload: Value) -> (Option<String>, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("host", "127.0.0.1")
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json");
    if let Some(session) = session {
        request = request.header("mcp-session-id", session);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(payload.to_string())).unwrap())
        .await
        .unwrap();
    assert!(response.status().is_success());
    let session = response
        .headers()
        .get("mcp-session-id")
        .map(|header| header.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 65_536).await.unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    let value = serde_json::from_str(text)
        .ok()
        .or_else(|| {
            text.lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .find_map(|line| serde_json::from_str(line).ok())
        })
        .unwrap_or(Value::Null);
    (session, value)
}

#[tokio::test]
async fn refresh_reads_committed_wal_writes_and_replaces_missing_pricing_fallback() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cache.db");
    let store = SqliteStore::open_with_max(&path, 2).await.unwrap();
    let writer = SqliteStore::open_with_max(&path, 2).await.unwrap();
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(writer.pool())
        .await
        .unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    let cache = Arc::new(SqlitePricingConfigSource::load(&store).await.unwrap());
    assert_eq!(
        cache.resolve_tool("cache-test", "missing").await.unwrap(),
        None
    );

    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(InMemorySpanExporter::default())
        .build();
    let cost = CostAttributor::new(
        "cache-test",
        cache.clone(),
        Arc::new(SqliteCostSink::new(&store)),
    )
    .with_sink_deadline(Duration::from_secs(10));
    let service = streamable_http(
        BrokerConfig {
            downstream: Downstream::Stdio {
                program: "python3".into(),
                args: vec![format!(
                    "{}/tests/fixtures/cost_stdio.py",
                    env!("CARGO_MANIFEST_DIR")
                )],
            },
            timeout: Duration::from_secs(3),
            tracer: provider.tracer("cache-test"),
        },
        cost.clone(),
    );
    let app = Router::new().nest_service("/mcp", service);
    let (session, result) = rpc(&app, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"cache-test","version":"1"}}})).await;
    assert!(result.get("result").is_some());
    let session = session.unwrap();
    rpc(
        &app,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    let call =
        |id| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"missing"}});
    let (_, response) = rpc(&app, Some(&session), call(2)).await;
    assert_eq!(response["result"]["content"][0]["text"], "missing");
    tokio::time::timeout(Duration::from_secs(12), cost.drain())
        .await
        .unwrap();

    writer
        .seed_pricing("cache-test", None, &fixed(123), 1)
        .await
        .unwrap();
    let model_json: String = sqlx::query_scalar(
        "SELECT model_json FROM pricing_models WHERE server_name = ? AND tool_name IS NULL",
    )
    .bind("cache-test")
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_str::<PricingModel>(&model_json).unwrap(),
        fixed(123)
    );
    assert_eq!(
        cache.resolve_tool("cache-test", "missing").await.unwrap(),
        None
    );
    cache.refresh().await.unwrap();
    assert_eq!(
        cache.resolve_tool("cache-test", "missing").await.unwrap(),
        Some(fixed(123))
    );

    let (_, response) = rpc(&app, Some(&session), call(3)).await;
    assert_eq!(response["result"]["content"][0]["text"], "missing");
    tokio::time::timeout(Duration::from_secs(12), cost.drain())
        .await
        .unwrap();
    let mut tx = writer.pool().begin().await.unwrap();
    let updated = sqlx::query(
        "UPDATE pricing_models SET model_json = ? WHERE server_name = ? AND tool_name IS NULL",
    )
    .bind(serde_json::to_string(&fixed(456)).unwrap())
    .bind("cache-test")
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    tx.commit().await.unwrap();
    let model_json: String = sqlx::query_scalar(
        "SELECT model_json FROM pricing_models WHERE server_name = ? AND tool_name IS NULL",
    )
    .bind("cache-test")
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_str::<PricingModel>(&model_json).unwrap(),
        fixed(456)
    );
    assert_eq!(
        cache.resolve_tool("cache-test", "missing").await.unwrap(),
        Some(fixed(123))
    );
    cache.refresh().await.unwrap();
    assert_eq!(
        cache.resolve_tool("cache-test", "missing").await.unwrap(),
        Some(fixed(456))
    );
    let (_, response) = rpc(&app, Some(&session), call(4)).await;
    assert_eq!(response["result"]["content"][0]["text"], "missing");
    tokio::time::timeout(Duration::from_secs(12), cost.drain())
        .await
        .unwrap();

    let (events, count) = store
        .list_cost_events("default", CostEventFilter::default(), 10, 0)
        .await
        .unwrap();
    assert_eq!(count, 3);
    let mut costs: Vec<_> = events
        .into_iter()
        .map(|event| event.cost_micro_cents)
        .collect();
    costs.sort_unstable();
    assert_eq!(costs, [0, 123, 456]);
    drop(app);
    provider.shutdown().unwrap();
    writer.close().await;
    store.close().await;
}

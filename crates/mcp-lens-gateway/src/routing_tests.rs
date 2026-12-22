use super::*;
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use mcp_lens_core::cost::CallStatus;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn request(
    app: &Router,
    path: &str,
    session: Option<&str>,
    payload: Value,
) -> (StatusCode, Option<String>, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "127.0.0.1:8080")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream");
    if let Some(session) = session {
        request = request.header("mcp-session-id", session);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(payload.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let session = response
        .headers()
        .get("mcp-session-id")
        .map(|v| v.to_str().unwrap().to_owned());
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    let parsed = serde_json::from_slice(&body)
        .ok()
        .or_else(|| {
            String::from_utf8_lossy(&body)
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .find_map(|line| serde_json::from_str(line).ok())
        })
        .unwrap_or(Value::Null);
    (status, session, parsed)
}

fn initialize() -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"routing-test","version":"1"}}})
}

#[tokio::test]
async fn empty_registry_bare_path_rejects_without_observation() {
    let store = Arc::new(SqliteStore::open_with_max(":memory:", 2).await.unwrap());
    let registry = routing::Registry::new(vec![], store.clone(), Some(11));
    let operations = Operations::default();
    let app = build_multi_app(
        HttpConfig::new("/mcp".into(), 8080).unwrap(),
        store.clone(),
        registry,
        operations.clone(),
        false,
    );
    let (status, session, response) = request(&app, "/mcp", None, initialize()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(session.is_none());
    assert_eq!(response["error"], "not_configured");
    assert_eq!(operations.connections(), 0);
    assert_eq!(store.summary().await.unwrap().requests, 0);
}

#[tokio::test]
async fn sole_server_bare_and_named_paths_share_the_same_session_manager() {
    let store = Arc::new(SqliteStore::open_with_max(":memory:", 2).await.unwrap());
    let provider = SdkTracerProvider::builder().build();
    let operations = Operations::default();
    let cost = persistence::cost_attributor(&store, "fixture".into())
        .await
        .unwrap();
    let http = HttpConfig::new("/mcp".into(), 8080).unwrap();
    let route = routing::ServerRoute::known(
        "fixture".into(),
        BrokerConfig {
            downstream: Downstream::Stdio {
                program: "python3".into(),
                args: vec![format!(
                    "{}/tests/fixtures/cost_stdio.py",
                    env!("CARGO_MANIFEST_DIR")
                )],
            },
            timeout: Duration::from_secs(2),
            tracer: provider.tracer("alias-test"),
        },
        cost.clone(),
        operations.clone(),
        &http,
        true,
    );
    let registry = routing::Registry::new(vec![route], store.clone(), None);
    let app = build_multi_app(
        http,
        store.clone(),
        registry.clone(),
        operations.clone(),
        true,
    );
    let (status, session, result) = request(&app, "/mcp", None, initialize()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(result.get("result").is_some());
    let session = session.unwrap();
    request(
        &app,
        "/mcp/fixture",
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    let (status, _, result) = request(
        &app,
        "/mcp/fixture",
        Some(&session),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"missing"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["result"]["content"][0]["text"], "missing");
    cost.drain().await;
    let (events, count) = store
        .list_cost_events(
            "default",
            mcp_lens_storage_sqlite::CostEventFilter::default(),
            10,
            0,
        )
        .await
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(events[0].server_name, "fixture");
    assert_eq!(events[0].status, CallStatus::Ok);
    registry.close_sessions();
    operations.close_connections();
    tokio::time::timeout(Duration::from_secs(2), operations.wait_connections_closed())
        .await
        .unwrap();
    assert_eq!(operations.connections(), 0);
}

#[tokio::test]
async fn rejected_routes_do_not_create_sessions_spans_or_cost_events() {
    use mcp_lens_core::cost::{InMemoryCostSink, InMemoryPricingConfigSource};
    use opentelemetry_sdk::trace::{InMemorySpanExporter, Sampler};
    use std::collections::HashMap;

    let store = Arc::new(SqliteStore::open_with_max(":memory:", 2).await.unwrap());
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_sampler(Sampler::AlwaysOn)
        .with_simple_exporter(exporter.clone())
        .build();
    let sink = Arc::new(InMemoryCostSink::default());
    let pricing = Arc::new(InMemoryPricingConfigSource::new(HashMap::new()));
    let unavailable_cost = CostAttributor::new("unavailable", pricing.clone(), sink.clone());
    let healthy_cost = CostAttributor::new("healthy", pricing, sink.clone());
    let operations = Operations::default();
    let http = HttpConfig::new("/mcp".into(), 8080).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let unavailable = routing::ServerRoute::enabled(
        "unavailable".into(),
        BrokerConfig {
            downstream: Downstream::Stdio {
                program: dir.path().join("missing-executable").display().to_string(),
                args: vec![],
            },
            timeout: Duration::from_millis(100),
            tracer: provider.tracer("rejection-test"),
        },
        unavailable_cost.clone(),
        operations.clone(),
        &http,
    );
    unavailable.check().await;
    let healthy = routing::ServerRoute::known(
        "healthy".into(),
        BrokerConfig {
            downstream: Downstream::Stdio {
                program: "python3".into(),
                args: vec![format!(
                    "{}/tests/fixtures/cost_stdio.py",
                    env!("CARGO_MANIFEST_DIR")
                )],
            },
            timeout: Duration::from_secs(2),
            tracer: provider.tracer("rejection-test"),
        },
        healthy_cost.clone(),
        operations.clone(),
        &http,
        true,
    );
    let registry = routing::Registry::new(
        vec![
            unavailable,
            routing::ServerRoute::disabled("disabled".into()),
            healthy,
        ],
        store.clone(),
        None,
    );
    let app = build_multi_app(
        http,
        store.clone(),
        registry.clone(),
        operations.clone(),
        true,
    );
    for (path, status, error, server) in [
        (
            "/mcp/unknown",
            StatusCode::NOT_FOUND,
            "unknown_server",
            "unknown",
        ),
        (
            "/mcp/disabled",
            StatusCode::NOT_FOUND,
            "disabled_server",
            "disabled",
        ),
        (
            "/mcp/unavailable",
            StatusCode::SERVICE_UNAVAILABLE,
            "downstream_unavailable",
            "unavailable",
        ),
    ] {
        for (payload, token) in [
            (initialize(), None),
            (
                json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"missing"}}),
                Some("not-a-session"),
            ),
        ] {
            let (actual, session, body) = request(&app, path, token, payload).await;
            assert_eq!(actual, status, "{path}");
            assert_eq!(body["error"], error, "{path}");
            assert_eq!(body["server_name"], server, "{path}");
            assert!(session.is_none(), "{path}");
            unavailable_cost.drain().await;
            healthy_cost.drain().await;
            assert!(exporter.get_finished_spans().unwrap().is_empty(), "{path}");
            assert!(sink.events().await.is_empty(), "{path}");
            assert_eq!(operations.connections(), 0, "{path}");
            assert_eq!(operations.inflight(), 0, "{path}");
            assert_eq!(store.summary().await.unwrap().requests, 0, "{path}");
        }
    }
    let (status, session, result) = request(&app, "/mcp/healthy", None, initialize()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(result.get("result").is_some());
    let session = session.unwrap();
    request(
        &app,
        "/mcp/healthy",
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    let (status, _, result) = request(
        &app,
        "/mcp/healthy",
        Some(&session),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"missing"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["result"]["content"][0]["text"], "missing");
    healthy_cost.drain().await;
    let events = sink.events().await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].server_name, "healthy");
    assert_eq!(exporter.get_finished_spans().unwrap().len(), 1);
    registry.close_sessions();
    operations.close_connections();
    tokio::time::timeout(Duration::from_secs(2), operations.wait_connections_closed())
        .await
        .unwrap();
}

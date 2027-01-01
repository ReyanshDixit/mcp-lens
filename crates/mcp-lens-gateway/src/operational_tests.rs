use super::*;
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use mcp_lens_core::{
    cost::{CallStatus, InMemoryCostSink, InMemoryPricingConfigSource},
    pricing::PricingModel,
    trace_context::parse_traceparent,
};
use opentelemetry::Value as OtelValue;
use opentelemetry_sdk::trace::{InMemorySpanExporter, Sampler};
use serde_json::{Value, json};
use std::collections::HashMap;
use tower::ServiceExt;

const PARENT: &str = "00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-01";

fn fixture() -> Downstream {
    Downstream::Stdio {
        program: "python3".into(),
        args: vec![format!(
            "{}/tests/fixtures/cost_stdio.py",
            env!("CARGO_MANIFEST_DIR")
        )],
    }
}

async fn state(port: u16, downstream: Downstream, provider: &SdkTracerProvider) -> GatewayState {
    GatewayState {
        http: HttpConfig::new("/mcp".into(), port).unwrap(),
        store: Arc::new(SqliteStore::open(":memory:").await.unwrap()),
        rate_microusd: None,
        broker: BrokerConfig {
            downstream,
            timeout: Duration::from_secs(2),
            tracer: provider.tracer("operational-test"),
        },
    }
}

fn price(sink: Arc<InMemoryCostSink>) -> CostAttributor {
    let source = InMemoryPricingConfigSource::new(HashMap::from([(
        "fixture".into(),
        PricingModel::Fixed {
            cost_micro_cents: 100_000,
        },
    )]));
    CostAttributor::new("fixture", Arc::new(source), sink)
}

async fn rpc(
    client: &reqwest::Client,
    base: &str,
    session: Option<&str>,
    payload: Value,
) -> (Option<String>, Value) {
    let mut request = client
        .post(format!("{base}/mcp"))
        .header("accept", "application/json, text/event-stream")
        .json(&payload);
    if let Some(session) = session {
        request = request.header("mcp-session-id", session);
    }
    let response = request.send().await.unwrap();
    assert!(response.status().is_success(), "HTTP {}", response.status());
    let session = response
        .headers()
        .get("mcp-session-id")
        .map(|value| value.to_str().unwrap().to_owned());
    let text = response.text().await.unwrap();
    let result = serde_json::from_str(&text)
        .ok()
        .or_else(|| {
            text.lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .find_map(|line| serde_json::from_str(line).ok())
        })
        .unwrap_or(Value::Null);
    (session, result)
}

async fn init(client: &reqwest::Client, base: &str) -> String {
    let (session, response) = rpc(client, base, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"_meta":{"traceparent":PARENT},"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"ops-test","version":"1"}}})).await;
    assert!(response.get("result").is_some());
    let session = session.unwrap();
    rpc(
        client,
        base,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    session
}

#[tokio::test]
async fn phases_one_through_three_correlate_span_cost_identity_and_metrics() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_sampler(Sampler::AlwaysOn)
        .with_simple_exporter(exporter.clone())
        .build();
    let sink = Arc::new(InMemoryCostSink::default());
    let cost = price(sink.clone());
    let operations = Operations::default();
    let app = build_operational_app(
        state(address.port(), fixture(), &provider).await,
        cost.clone(),
        operations,
    );
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base = format!("http://{address}");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(
        client
            .get(format!("{base}/healthz"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        client
            .get(format!("{base}/readyz"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let session = init(&client, &base).await;
    let (_, response) = rpc(&client, &base, Some(&session), json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"missing","_meta":{"traceparent":PARENT,"identity":{"subject":"caller","email":"caller@example.test","role":"reader"}}}})).await;
    assert_eq!(response["result"]["content"][0]["text"], "missing");
    cost.drain().await;
    let spans = exporter.get_finished_spans().unwrap();
    let events = sink.events().await;
    assert_eq!(spans.len(), 1);
    assert_eq!(events.len(), 1);
    let span = &spans[0];
    let event = &events[0];
    assert_eq!(
        span.parent_span_id,
        parse_traceparent(PARENT).unwrap().span_id()
    );
    assert_eq!(
        event.trace_id.as_deref(),
        Some(span.span_context.trace_id().to_string().as_str())
    );
    assert_eq!(
        event.span_id.as_deref(),
        Some(span.span_context.span_id().to_string().as_str())
    );
    assert!(
        span.attributes
            .iter()
            .any(|attribute| attribute.key.as_str() == "mcp.tool.call.id"
                && attribute.value == OtelValue::from(event.tool_call_id.clone()))
    );
    assert_eq!(event.caller.subject, "caller");
    assert_eq!(event.caller.email.as_deref(), Some("caller@example.test"));
    assert_eq!(event.caller.role.as_deref(), Some("reader"));
    assert_eq!(event.cost_micro_cents, 100_000);
    assert_eq!(event.tenant_id, "default");
    let metrics = client
        .get(format!("{base}/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(metrics.contains(
        "mcp_lens_tool_calls_total{server=\"fixture\",tool=\"missing\",status=\"ok\"} 1"
    ));
    assert!(
        metrics.contains(
            "mcp_lens_cost_micro_cents_total{server=\"fixture\",tool=\"missing\"} 100000"
        )
    );
    assert!(metrics.contains(
        "mcp_lens_request_duration_seconds_count{server=\"fixture\",tool=\"missing\"} 1"
    ));
    assert!(metrics.contains("mcp_lens_inflight_requests 0"));
    server.abort();
}

#[tokio::test]
async fn readiness_reports_unloaded_registry_and_shutdown() {
    let provider = SdkTracerProvider::builder().build();
    let operations = Operations::default();
    let sink = Arc::new(InMemoryCostSink::default());
    let app = build_operational_app(
        state(
            8080,
            Downstream::Http {
                url: "invalid".into(),
            },
            &provider,
        )
        .await,
        price(sink),
        operations.clone(),
    );
    let probe = || {
        Request::builder()
            .uri("/readyz")
            .header("host", "127.0.0.1:8080")
            .body(Body::empty())
            .unwrap()
    };
    let response = app.clone().oneshot(probe()).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body["failed_checks"], json!(["downstream_registry_loaded"]));
    operations.stop_accepting();
    let response = app.oneshot(probe()).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(
        body["failed_checks"],
        json!(["gateway_initialized", "downstream_registry_loaded"])
    );
}

#[tokio::test(start_paused = true)]
async fn grace_drains_completed_calls_and_forces_overdue_calls() {
    let operations = Operations::default();
    let guard = operations.enter().unwrap();
    tokio::spawn(async move {
        drop(guard);
    });
    assert_eq!(
        operational::wait_for_grace(&operations, Duration::from_millis(73)).await,
        0
    );
    assert_eq!(operations.inflight(), 0);
    assert!(operations.enter().is_none());

    let operations = Operations::default();
    let guard = operations.enter().unwrap();
    let start = tokio::time::Instant::now();
    assert_eq!(
        operational::wait_for_grace(&operations, Duration::from_millis(73)).await,
        1
    );
    assert_eq!(
        tokio::time::Instant::now() - start,
        Duration::from_millis(73)
    );
    operations.cancelled().await;
    drop(guard);
    assert_eq!(operations.inflight(), 0);
}

#[tokio::test]
async fn force_cancellation_returns_error_and_records_cost() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let provider = SdkTracerProvider::builder().build();
    let sink = Arc::new(InMemoryCostSink::default());
    let cost = price(sink.clone());
    let operations = Operations::default();
    let app = build_operational_app(
        state(address.port(), fixture(), &provider).await,
        cost.clone(),
        operations.clone(),
    );
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base = format!("http://{address}");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let session = init(&client, &base).await;
    let call = tokio::spawn(async move {
        rpc(
            &client,
            &base,
            Some(&session),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"hang"}}),
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(1), async {
        while operations.inflight() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        operational::wait_for_grace(&operations, Duration::ZERO).await,
        1
    );
    let (_, response) = call.await.unwrap();
    assert_eq!(response["error"]["code"], -32003);
    cost.drain().await;
    let events = sink.events().await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].status, CallStatus::Error);
    assert_eq!(operations.inflight(), 0);
    task.abort();
}

#[tokio::test]
async fn metrics_response_disallows_caching() {
    let provider = SdkTracerProvider::builder().build();
    let app = build_operational_app(
        state(8080, fixture(), &provider).await,
        price(Arc::new(InMemoryCostSink::default())),
        Operations::default(),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .header("host", "localhost:8080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[axum::http::header::CACHE_CONTROL],
        "no-store"
    );
    assert_eq!(
        response.headers()[axum::http::header::CONTENT_TYPE],
        "text/plain; version=0.0.4; charset=utf-8"
    );
}

#[tokio::test]
async fn configured_nonloopback_host_initializes_mcp_session() {
    let provider = SdkTracerProvider::builder().build();
    let mut gateway = state(8080, fixture(), &provider).await;
    gateway.http.allowed_hosts = vec!["proxy.example".into(), "fixed.example:443".into()];
    let app = build_operational_app(
        gateway,
        price(Arc::new(InMemoryCostSink::default())),
        Operations::default(),
    );
    let payload = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"host-test","version":"1"}}});
    for host in ["PROXY.EXAMPLE:8443", "FIXED.EXAMPLE:443"] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header("host", host)
                    .header("accept", "application/json, text/event-stream")
                    .header("content-type", "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            response.status().is_success(),
            "{host}: {}",
            response.status()
        );
        assert!(response.headers().contains_key("mcp-session-id"));
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        let result: Value = serde_json::from_str(text)
            .ok()
            .or_else(|| {
                text.lines()
                    .filter_map(|line| line.strip_prefix("data: "))
                    .find_map(|line| serde_json::from_str(line).ok())
            })
            .unwrap();
        assert!(result.get("result").is_some(), "{host}: {result}");
    }
}

#[tokio::test]
async fn readiness_checks_storage_not_overflowing_legacy_aggregates() {
    let provider = SdkTracerProvider::builder().build();
    let gateway = state(8080, fixture(), &provider).await;
    let store = gateway.store.clone();
    for _ in 0..2 {
        sqlx::query("INSERT INTO request_spans(method,status,duration_micros,cost_microusd) VALUES ('POST',200,1,?)")
            .bind(i64::MAX)
            .execute(store.pool())
            .await
            .unwrap();
    }
    assert_eq!(
        store.summary().await.unwrap().cost_microusd,
        2 * i128::from(i64::MAX)
    );
    let app = build_operational_app(
        gateway,
        price(Arc::new(InMemoryCostSink::default())),
        Operations::default(),
    );
    let probe = || {
        Request::builder()
            .uri("/readyz")
            .header("host", "127.0.0.1:8080")
            .body(Body::empty())
            .unwrap()
    };
    let response = app.clone().oneshot(probe()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    store.close().await;
    let response = app.oneshot(probe()).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        body["failed_checks"]
            .as_array()
            .unwrap()
            .contains(&json!("storage_reachable"))
    );
}

#[tokio::test(start_paused = true)]
async fn dashboard_request_deadline_is_bounded() {
    let app = Router::new()
        .route(
            "/",
            get(|| async { std::future::pending::<StatusCode>().await }),
        )
        .layer(middleware::from_fn(dashboard_deadline));
    let start = tokio::time::Instant::now();
    let response = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(start.elapsed(), Duration::from_secs(10));
}

#[tokio::test]
async fn metrics_endpoint_reports_observed_storage_failure_and_retention_counts() {
    let provider = SdkTracerProvider::builder().build();
    let gateway = state(8080, fixture(), &provider).await;
    let store = gateway.store.clone();
    let operations = Operations::default();
    let app = build_operational_app(
        gateway,
        price(Arc::new(InMemoryCostSink::default())),
        operations.clone(),
    );
    store.close().await;
    assert!(store.get_tenant("default").await.is_err());
    store.record_retention_run(true);
    store.record_retention_run(false);
    let scrape = app
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .header("host", "localhost:8080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scrape.status(), StatusCode::OK);
    let body = to_bytes(scrape.into_body(), 65536).await.unwrap();
    let body = std::str::from_utf8(&body).unwrap();
    for expected in [
        "mcp_lens_storage_errors_total{operation=\"get_tenant\"} 1",
        "mcp_lens_retention_runs_total{status=\"success\"} 1",
        "mcp_lens_retention_runs_total{status=\"error\"} 1",
        "mcp_lens_otlp_export_failures_total 0",
    ] {
        assert!(
            body.lines().any(|line| line == expected),
            "{expected}: {body}"
        );
    }
}

#[tokio::test]
async fn invalid_origins_do_not_create_mcp_sessions_or_costs() {
    let provider = SdkTracerProvider::builder().build();
    let gateway = state(8080, fixture(), &provider).await;
    let operations = Operations::default();
    let sink = Arc::new(InMemoryCostSink::default());
    let app = build_operational_app(gateway, price(sink.clone()), operations.clone());
    let payload = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"origin-test","version":"1"}}});
    for path in ["/mcp", "/mcp/fixture"] {
        for origin in [
            "https://untrusted-origin.invalid",
            "null",
            "http://localhost:9999",
            "http://localhost:8080/path",
            "http://localhost:8080?x=y",
            "http://localhost:8080#fragment",
            "http://user@localhost:8080",
            "http://localhost:*",
            "",
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(path)
                        .header("host", "localhost:8080")
                        .header("origin", origin)
                        .header("accept", "application/json, text/event-stream")
                        .header("content-type", "application/json")
                        .body(Body::from(payload.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::FORBIDDEN,
                "{path} {origin:?}"
            );
            assert!(!response.headers().contains_key("mcp-session-id"));
        }
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header("host", "localhost:8080")
                    .header("origin", "http://localhost:8080")
                    .header("origin", "https://untrusted-origin.invalid")
                    .header("accept", "application/json, text/event-stream")
                    .header("content-type", "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "duplicate Origin at {path}"
        );
    }
    assert_eq!(operations.connections(), 0);
    assert_eq!(operations.inflight(), 0);
    assert!(sink.events().await.is_empty());
}

#[tokio::test]
async fn local_explicit_and_absent_origins_preserve_mcp_sessions() {
    let provider = SdkTracerProvider::builder().build();
    let mut gateway = state(8080, fixture(), &provider).await;
    gateway
        .http
        .allowed_origins
        .push("https://console.example:443".into());
    let operations = Operations::default();
    let sink = Arc::new(InMemoryCostSink::default());
    let app = build_operational_app(gateway, price(sink.clone()), operations.clone());
    for (path, origin) in [
        ("/mcp", None),
        ("/mcp/fixture", Some("http://localhost:8080")),
        ("/mcp", Some("https://console.example")),
    ] {
        let request = |method: &str,
                       session: Option<&str>,
                       payload: Option<Value>,
                       origin: Option<&str>| {
            let mut builder = Request::builder()
                .method(method)
                .uri(path)
                .header("host", "localhost:8080")
                .header("accept", "application/json, text/event-stream")
                .header("content-type", "application/json")
                .header("mcp-protocol-version", "2025-11-25");
            if let Some(session) = session {
                builder = builder.header("mcp-session-id", session);
            }
            if let Some(origin) = origin {
                builder = builder.header("origin", origin);
            }
            builder
                .body(payload.map_or_else(Body::empty, |payload| Body::from(payload.to_string())))
                .unwrap()
        };
        let response = app.clone().oneshot(request("POST", None, Some(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"origin-test","version":"1"}}})), origin)).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path} {origin:?}");
        let session = response.headers()["mcp-session-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let _ = to_bytes(response.into_body(), 65536).await.unwrap();
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                Some(&session),
                Some(json!({"jsonrpc":"2.0","method":"notifications/initialized"})),
                origin,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        for method in ["GET", "DELETE", "POST"] {
            let response = app.clone().oneshot(request(method, Some(&session), Some(json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{}}})), Some("https://untrusted-origin.invalid"))).await.unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {path}");
        }
        let response = app.clone().oneshot(request("POST", Some(&session), Some(json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo","arguments":{}}})), origin)).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("\"result\""));
        let response = app
            .clone()
            .oneshot(request("DELETE", Some(&session), None, origin))
            .await
            .unwrap();
        assert!(response.status().is_success());
    }
    tokio::time::timeout(Duration::from_secs(2), sink.wait_for_count(3))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sink.events().await.len(), 3);
}

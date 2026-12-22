use super::*;
use mcp_lens_core::pricing::PricingModel;
use mcp_lens_storage_sqlite::{CostEventFilter, SqliteSpanExporter};
use serde_json::{Value, json};

#[test]
fn dashboard_routes_cannot_be_mcp_listener_path() {
    for path in [
        "/",
        "/calls",
        "/servers",
        "/cost",
        "/calls/anything",
        "/calls/anything/more",
    ] {
        assert!(HttpConfig::new(path.into(), 8080).is_err(), "{path}");
    }
    for path in ["/mcp", "/calls-v2", "/servers/mcp", "/costs"] {
        assert!(HttpConfig::new(path.into(), 8080).is_ok(), "{path}");
    }
}

async fn rpc(
    client: &reqwest::Client,
    url: &str,
    session: Option<&str>,
    payload: Value,
) -> (Option<String>, Value) {
    let mut request = client
        .post(url)
        .header("accept", "application/json, text/event-stream")
        .json(&payload);
    if let Some(session) = session {
        request = request.header("mcp-session-id", session);
    }
    let response = request.send().await.unwrap();
    assert!(response.status().is_success());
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

#[tokio::test(flavor = "multi_thread")]
async fn gateway_tool_call_appears_in_calls_and_trace_detail() {
    let store = Arc::new(SqliteStore::open(":memory:").await.unwrap());
    store
        .seed_pricing(
            "ui-fixture",
            None,
            &PricingModel::Fixed {
                cost_micro_cents: 1_230_000,
            },
            1_700_000_000_000,
        )
        .await
        .unwrap();
    let cost = persistence::cost_attributor(&store, "ui-fixture".into())
        .await
        .unwrap();
    let provider = SdkTracerProvider::builder()
        .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
        .with_batch_exporter(SqliteSpanExporter::new(&store))
        .build();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let operations = Operations::default();
    let state = GatewayState {
        store: store.clone(),
        rate_microusd: None,
        http: HttpConfig::new("/mcp".into(), address.port()).unwrap(),
        broker: BrokerConfig {
            downstream: Downstream::Stdio {
                program: "python3".into(),
                args: vec![format!(
                    "{}/tests/fixtures/cost_stdio.py",
                    env!("CARGO_MANIFEST_DIR")
                )],
            },
            timeout: Duration::from_secs(2),
            tracer: provider.tracer("dashboard-test"),
        },
    };
    let app = build_operational_app(state, cost.clone(), operations.clone());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stopped.await;
            })
            .await
            .unwrap();
    });
    let base = format!("http://{address}");
    let url = format!("{base}/mcp");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let (session,init)=rpc(&client,&url,None,json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"dashboard-test","version":"1"}}})).await;
    assert!(init.get("result").is_some());
    let session = session.unwrap();
    rpc(
        &client,
        &url,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    let (_,result)=rpc(&client,&url,Some(&session),json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"missing","_meta":{"traceparent":"00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-01","identity":{"subject":"dashboard-caller","email":"dashboard@example.test"}}}})).await;
    assert_eq!(result["result"]["content"][0]["text"], "missing");
    cost.drain().await;
    let flush = provider.clone();
    tokio::task::spawn_blocking(move || flush.force_flush())
        .await
        .unwrap()
        .unwrap();
    let (events, count) = store
        .list_cost_events("default", CostEventFilter::default(), 10, 0)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let event = &events[0];
    let response = client.get(format!("{base}/calls")).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = response.text().await.unwrap();
    for text in [
        "ui-fixture",
        "missing",
        "$0.0123",
        event.tool_call_id.as_str(),
    ] {
        assert!(html.contains(text), "missing {text}");
    }
    let response = client
        .get(format!("{base}/calls/{}", event.tool_call_id))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = response.text().await.unwrap();
    for text in [
        "dashboard-caller",
        "dashboard@example.test",
        "$0.0123",
        "1230000",
        "Trace hierarchy",
        event.span_id.as_deref().unwrap(),
        "00f067aa0ba902b7",
        "parent span from external system",
    ] {
        assert!(html.contains(text), "missing {text}");
    }
    operations.stop_accepting();
    stop.send(()).unwrap();
    server.await.unwrap();
    tokio::task::spawn_blocking(move || provider.shutdown())
        .await
        .unwrap()
        .unwrap();
    store.close().await;
    assert!(store.pool().is_closed());
}

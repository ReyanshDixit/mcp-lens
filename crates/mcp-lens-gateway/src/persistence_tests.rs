use super::*;
use mcp_lens_core::{
    cost::CallStatus,
    pricing::{CostSource, PricingModel},
};
use mcp_lens_storage_sqlite::{CostEventFilter, SqliteSpanExporter};
use serde_json::{Value, json};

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
async fn startup_sqlite_pricing_persists_tool_and_span_then_closes_pool() {
    let store = Arc::new(SqliteStore::open(":memory:").await.unwrap());
    assert_eq!(
        store.get_tenant("default").await.unwrap().unwrap().name,
        "default"
    );
    let model = PricingModel::Fixed {
        cost_micro_cents: 100_000,
    };
    store
        .seed_pricing("fixture", Some("missing"), &model, 1_700_000_000_000)
        .await
        .unwrap();
    let cost = persistence::cost_attributor(&store, "fixture".into())
        .await
        .unwrap();
    let provider = SdkTracerProvider::builder()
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
            tracer: provider.tracer("sqlite-test"),
        },
    };
    persistence::register_server(&store, "fixture", &state.broker.downstream)
        .await
        .unwrap();
    let servers = store.list_servers().await.unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].name, "fixture");
    assert_eq!(servers[0].transport, "stdio");
    assert!(servers[0].enabled);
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
    let url = format!("http://{address}/mcp");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let (session, init) = rpc(&client,&url,None,json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"sqlite-test","version":"1"}}})).await;
    assert!(init.get("result").is_some());
    let session = session.unwrap();
    rpc(
        &client,
        &url,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    let (_, response) = rpc(&client,&url,Some(&session),json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"missing","_meta":{"traceparent":"00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-01","identity":{"subject":"persisted"}}}})).await;
    assert_eq!(response["result"]["content"][0]["text"], "missing");
    operations.stop_accepting();
    stop.send(()).unwrap();
    server.await.unwrap();
    cost.drain().await;
    tokio::task::spawn_blocking(move || provider.shutdown())
        .await
        .unwrap()
        .unwrap();
    let (events, count) = store
        .list_cost_events("default", CostEventFilter::default(), 10, 0)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let event = &events[0];
    assert_eq!(event.cost_micro_cents, 100_000);
    assert_eq!(event.cost_source, CostSource::PricingModel);
    assert_eq!(event.pricing_model, Some(model));
    assert_eq!(event.caller.subject, "persisted");
    assert_eq!(event.status, CallStatus::Ok);
    let spans = store
        .span_by_trace_id(event.trace_id.as_deref().unwrap())
        .await
        .unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(Some(spans[0].span_id.as_str()), event.span_id.as_deref());
    assert_eq!(spans[0].parent_span_id, "00f067aa0ba902b7");
    let attrs: Value = serde_json::from_str(&spans[0].attributes_json).unwrap();
    assert_eq!(attrs["mcp.tool.call.id"], event.tool_call_id);
    store.close().await;
    assert!(store.pool().is_closed());
}

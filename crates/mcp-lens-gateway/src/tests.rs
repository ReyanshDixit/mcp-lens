use super::*;
use axum::{
    Json,
    body::{Body, to_bytes},
    http::{HeaderMap, Method, Request},
    response::IntoResponse,
    routing::post,
};
use opentelemetry::{
    Value as OtelValue,
    trace::{SpanId, Status, TraceId},
};
use opentelemetry_sdk::trace::InMemorySpanExporter;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, Write},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tower::ServiceExt;

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct HttpFixture {
    identities: Mutex<HashMap<String, String>>,
    next: AtomicU64,
}

fn default_http() -> HttpConfig {
    HttpConfig::new("/mcp".into(), 8080).unwrap()
}

const PARENT: &str = "00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-01";

async fn rpc(app: &Router, session: Option<&str>, payload: Value) -> (Option<String>, Value) {
    rpc_at(app, &default_http(), session, payload).await
}

async fn rpc_at(
    app: &Router,
    http: &HttpConfig,
    session: Option<&str>,
    payload: Value,
) -> (Option<String>, Value) {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(http.path.as_str())
        .header("host", format!("127.0.0.1:{}", http.port))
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
    let status = response.status();
    assert!(status.is_success(), "HTTP {status}");
    let session = response
        .headers()
        .get("mcp-session-id")
        .map(|value| value.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    let value = if let Ok(value) = serde_json::from_str(text) {
        value
    } else {
        text.lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .find_map(|line| serde_json::from_str(line).ok())
            .unwrap_or(Value::Null)
    };
    (session, value)
}

async fn fixture_http(
    State(fixture): State<Arc<HttpFixture>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let method = payload["method"].as_str().unwrap();
    let id = payload["id"].clone();
    let params = &payload["params"];
    let (session, identity) = if method == "initialize" {
        let identity = params["clientInfo"]["name"].as_str().unwrap().to_owned();
        let session = format!("mock-{}", fixture.next.fetch_add(1, Ordering::Relaxed));
        fixture
            .identities
            .lock()
            .unwrap()
            .insert(session.clone(), identity.clone());
        (session, identity)
    } else {
        let session = headers["mcp-session-id"].to_str().unwrap().to_owned();
        let identity = fixture
            .identities
            .lock()
            .unwrap()
            .get(&session)
            .expect("known downstream session")
            .clone();
        (session, identity)
    };
    if method.starts_with("notifications/") {
        return StatusCode::ACCEPTED.into_response();
    }
    let body = match method {
        "initialize" => {
            json!({"result": {"protocolVersion": "2025-06-18", "capabilities":{"tools":{}}, "serverInfo":{"name":"http-fixture","version":"1"}}})
        }
        "tools/list" => {
            assert_eq!(params["cursor"], "opaque");
            json!({"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}})
        }
        "tools/call" => match params["name"].as_str().unwrap() {
            "hang" => std::future::pending::<Value>().await,
            "identity" => json!({"result":{"content":[{"type":"text","text":identity}]}}),
            "error" => {
                json!({"error":{"code":-32123,"message":"fixture failure","data":{"detail":"unchanged"}}})
            }
            _ => {
                for name in ["traceparent", "tracestate", "baggage"] {
                    if let Some(value) = params["_meta"][name].as_str() {
                        assert_eq!(headers[name], value);
                    }
                }
                json!({"result":{"content":[{"type":"text","text":params.to_string()}]}})
            }
        },
        _ => json!({"result":{"forwarded":method}}),
    };
    let mut body = body;
    body["id"] = id;
    body["jsonrpc"] = json!("2.0");
    let mut response = Json(body).into_response();
    if method == "initialize" {
        response
            .headers_mut()
            .insert("mcp-session-id", session.parse().unwrap());
    }
    response
}

async fn exercise(downstream: Downstream, expected_server: &str, expected_protocol: &str) {
    let log = LogBuffer::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .without_time()
        .with_writer(move || writer.clone())
        .finish();
    let _log_guard = tracing::subscriber::set_default(subscriber);
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
        .with_simple_exporter(exporter.clone())
        .build();
    let store = Arc::new(SqliteStore::open(":memory:").await.unwrap());
    let app = build_app(GatewayState {
        store: store.clone(),
        http: default_http(),
        rate_microusd: Some(125),
        broker: BrokerConfig {
            downstream,
            timeout: Duration::from_millis(1000),
            tracer: provider.tracer("test"),
        },
    });
    let (session, init) = rpc(&app, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}})).await;
    let session = session.unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], expected_server);
    assert_eq!(init["result"]["capabilities"]["tools"], json!({}));
    assert_eq!(init["result"]["protocolVersion"], expected_protocol);
    rpc(
        &app,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    let (_, list) = rpc(
        &app,
        Some(&session),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"cursor":"opaque"}}),
    )
    .await;
    assert_eq!(list["result"]["tools"][0]["name"], "echo");
    let (_, custom) = rpc(
        &app,
        Some(&session),
        json!({"jsonrpc":"2.0","id":3,"method":"example/custom","params":{"hello":"world"}}),
    )
    .await;
    assert_eq!(custom["result"]["forwarded"], "example/custom");
    let (_, call) = rpc(&app, Some(&session), json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"echo","arguments":{"value":7},"_meta":{"traceparent":PARENT,"tracestate":"foo=bar","baggage":"user=sample","custom":"intact"}}})).await;
    assert_eq!(call["id"], 4);
    let echoed: Value =
        serde_json::from_str(call["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(echoed["arguments"], json!({"value":7}));
    assert_eq!(echoed["_meta"]["custom"], "intact");
    assert_eq!(echoed["_meta"]["tracestate"], "foo=bar");
    assert_eq!(echoed["_meta"]["baggage"], "user=sample");
    let spans = exporter.get_finished_spans().unwrap();
    assert_eq!(spans.len(), 1);
    let span = &spans[0];
    assert_eq!(
        span.parent_span_id,
        mcp_lens_core::trace_context::parse_traceparent(PARENT)
            .unwrap()
            .span_id()
    );
    assert_eq!(
        span.span_context.trace_id(),
        TraceId::from_hex("0af7651916cd43dd8448eb211c80319c").unwrap()
    );
    assert_eq!(
        echoed["_meta"]["traceparent"],
        format!(
            "00-{}-{}-01",
            span.span_context.trace_id(),
            span.span_context.span_id()
        )
    );
    for (key, value) in [
        ("mcp.method.name", "tools/call"),
        ("mcp.session.id", session.as_str()),
        ("mcp.protocol.version", expected_protocol),
        ("mcp.tool.name", "echo"),
    ] {
        assert!(
            span.attributes
                .iter()
                .any(|attr| attr.key.as_str() == key
                    && attr.value == OtelValue::from(value.to_owned())),
            "missing {key}: {:?}",
            span.attributes
        );
    }
    let (_, malformed) = rpc(&app, Some(&session), json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"echo","_meta":{"traceparent":"invalid"}}})).await;
    assert!(malformed.get("result").is_some());
    let spans = exporter.get_finished_spans().unwrap();
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[1].parent_span_id, SpanId::INVALID);
    assert!(
        String::from_utf8(log.0.lock().unwrap().clone())
            .unwrap()
            .contains("invalid MCP traceparent; starting a root span")
    );
    let (_, error) = rpc(
        &app,
        Some(&session),
        json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"error"}}),
    )
    .await;
    assert_eq!(
        error["error"],
        json!({"code":-32123,"message":"fixture failure","data":{"detail":"unchanged"}})
    );
    let (_, timed_out) = rpc(
        &app,
        Some(&session),
        json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"hang"}}),
    )
    .await;
    assert_eq!(timed_out["error"]["code"], -32001);
    assert_eq!(
        timed_out["error"]["message"],
        "Downstream request timed out"
    );
    let spans = exporter.get_finished_spans().unwrap();
    assert_eq!(spans.len(), 4);
    assert_eq!(spans[2].status, Status::error("fixture failure"));
    assert_eq!(
        spans[3].status,
        Status::error("Downstream request timed out")
    );
    for (span, code) in [(&spans[2], -32123), (&spans[3], -32001)] {
        assert!(
            span.attributes
                .iter()
                .any(
                    |attribute| attribute.key.as_str() == "rpc.jsonrpc.error_code"
                        && attribute.value == OtelValue::I64(code)
                )
        );
        assert!(
            span.attributes
                .iter()
                .any(|attribute| attribute.key.as_str() == "error.type"
                    && attribute.value == OtelValue::from(code.to_string()))
        );
        assert!(span.end_time >= span.start_time);
    }
    let (_, recovered) = rpc(&app, Some(&session), json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"echo","arguments":{"after":"timeout"}}})).await;
    assert!(recovered.get("result").is_some());
    assert_eq!(exporter.get_finished_spans().unwrap().len(), 5);
    assert_eq!(store.summary().await.unwrap().cost_microusd, 1125);
    let rejected = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("host", "untrusted.example:8080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn stdio_round_trip() {
    exercise(
        Downstream::Stdio {
            program: "python3".into(),
            args: vec![format!(
                "{}/tests/fixtures/stdio.py",
                env!("CARGO_MANIFEST_DIR")
            )],
        },
        "stdio-fixture",
        "2025-11-25",
    )
    .await;
}

#[tokio::test]
async fn http_round_trip() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/mcp", post(fixture_http))
                .with_state(Arc::new(HttpFixture::default())),
        )
        .await
        .unwrap();
    });
    exercise(Downstream::Http { url }, "http-fixture", "2025-06-18").await;
    server.abort();
}

async fn isolated_sessions(downstream: Downstream) {
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
        .with_simple_exporter(exporter.clone())
        .build();
    let http = HttpConfig::new("/custom/broker".into(), 19080).unwrap();
    let app = build_app(GatewayState {
        store: Arc::new(SqliteStore::open(":memory:").await.unwrap()),
        http: http.clone(),
        rate_microusd: None,
        broker: BrokerConfig {
            downstream,
            timeout: Duration::from_secs(1),
            tracer: provider.tracer("isolation"),
        },
    });
    let open = |name: &str| json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":name,"version":"1"}}});
    let (a, b) = tokio::join!(
        rpc_at(&app, &http, None, open("alice")),
        rpc_at(&app, &http, None, open("bob"))
    );
    let alice = a.0.unwrap();
    let bob = b.0.unwrap();
    assert_ne!(alice, bob);
    assert!(a.1.get("result").is_some() && b.1.get("result").is_some());
    let initialized = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    tokio::join!(
        rpc_at(&app, &http, Some(&alice), initialized.clone()),
        rpc_at(&app, &http, Some(&bob), initialized)
    );
    let list = json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"cursor":"opaque"}});
    tokio::join!(
        rpc_at(&app, &http, Some(&alice), list.clone()),
        rpc_at(&app, &http, Some(&bob), list)
    );
    let identity =
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"identity"}});
    let ((_, a), (_, b)) = tokio::join!(
        rpc_at(&app, &http, Some(&alice), identity.clone()),
        rpc_at(&app, &http, Some(&bob), identity.clone()),
    );
    assert_eq!(a["id"], 3);
    assert_eq!(b["id"], 3);
    assert_eq!(a["result"]["content"][0]["text"], "alice");
    assert_eq!(b["result"]["content"][0]["text"], "bob");
    let spans = exporter.get_finished_spans().unwrap();
    assert_eq!(spans.len(), 2);
    for session in [&alice, &bob] {
        assert_eq!(
            spans
                .iter()
                .filter(|span| span
                    .attributes
                    .iter()
                    .any(|attribute| attribute.key.as_str() == "mcp.session.id"
                        && attribute.value == OtelValue::from(session.to_string())))
                .count(),
            1
        );
    }
    let rejected = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&http.path)
                .header("host", "127.0.0.1:8080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::FORBIDDEN);
    let old_path = app
        .oneshot(
            Request::builder()
                .uri("/mcp")
                .header("host", "127.0.0.1:19080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old_path.status(), StatusCode::NOT_FOUND);
    assert_eq!(http.bind_address().port(), 19080);
}

#[tokio::test]
async fn concurrent_stdio_sessions_are_isolated() {
    isolated_sessions(Downstream::Stdio {
        program: "python3".into(),
        args: vec![format!(
            "{}/tests/fixtures/stdio.py",
            env!("CARGO_MANIFEST_DIR")
        )],
    })
    .await;
}

#[tokio::test]
async fn concurrent_http_sessions_are_isolated() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/mcp", post(fixture_http))
                .with_state(Arc::new(HttpFixture::default())),
        )
        .await
        .unwrap();
    });
    isolated_sessions(Downstream::Http { url }).await;
    server.abort();
}

#[test]
fn config_rejects_invalid_routes_and_ports() {
    for path in [
        "/",
        "/health",
        "relative",
        "/{wildcard}",
        "/a//b",
        "/a?b",
        "/../a",
    ] {
        assert!(HttpConfig::new(path.into(), 8080).is_err(), "{path}");
    }
    assert!(HttpConfig::new("/mcp".into(), 0).is_err());
}

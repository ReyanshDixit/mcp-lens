use super::*;
use axum::{
    Json,
    body::{Body, to_bytes},
    http::{Method, Request},
    response::IntoResponse,
    routing::post,
};
use mcp_lens_core::{
    cost::{
        CallStatus, CallerIdentity, CostError, CostEvent, CostSink, InMemoryCostSink,
        InMemoryPricingConfigSource, PricingConfigSource,
    },
    pricing::{CostSource, PricingModel},
};
use opentelemetry_sdk::trace::InMemorySpanExporter;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Write},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tower::ServiceExt;

#[derive(Clone, Default)]
struct CostLog(Arc<Mutex<Vec<u8>>>);

impl Write for CostLog {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn capture_logs() -> (CostLog, tracing::dispatcher::DefaultGuard) {
    let log = CostLog::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .without_time()
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || writer.clone())
        .finish();
    (log, tracing::subscriber::set_default(subscriber))
}

async fn rpc(
    app: &Router,
    session: Option<&str>,
    payload: Value,
    caller_headers: &[(&str, &str)],
) -> (Option<String>, Value) {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header("host", "127.0.0.1:8080")
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json");
    if let Some(session) = session {
        request = request.header("mcp-session-id", session);
    }
    for (name, value) in caller_headers {
        request = request.header(*name, *value);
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
        .map(|value| value.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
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

fn response_result(tool: &str) -> Value {
    let mut result = json!({"content":[{"type":"text","text":tool}]});
    match tool {
        "oversized" => result["content"][0]["text"] = json!("x".repeat(1024)),
        "annotated" => result["_meta"] = json!({"cost":{"total_micro_cents":30,"currency":"USD"}}),
        "tokens" => {
            result["_meta"] =
                json!({"cost":{"prompt_tokens":1000,"completion_tokens":500,"currency":"usd"}})
        }
        "malformed" => result["_meta"] = json!({"cost":{"total_micro_cents":"wrong"}}),
        "currency" => result["_meta"] = json!({"cost":{"total_micro_cents":100,"currency":"EUR"}}),
        "negative" => result["_meta"] = json!({"cost":{"total_micro_cents":-1}}),
        "tool_error" => {
            result["isError"] = json!(true);
            result["_meta"] = json!({"cost":{"total_micro_cents":7}});
        }
        _ => {}
    }
    result
}

async fn http_fixture(Json(payload): Json<Value>) -> Response {
    let method = payload["method"].as_str().unwrap();
    let id = payload["id"].clone();
    if method.starts_with("notifications/") {
        return StatusCode::ACCEPTED.into_response();
    }
    let mut body = match method {
        "initialize" => {
            json!({"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"cost-fixture","version":"1"}}})
        }
        "tools/call" => {
            let tool = payload["params"]["name"].as_str().unwrap();
            match tool {
                "hang" => std::future::pending::<Value>().await,
                "unexpected" => json!({"result":{"tools":[]}}),
                "error" => {
                    json!({"error":{"code":-32123,"message":"original error","data":{"detail":"unchanged"}}})
                }
                _ => json!({"result":response_result(tool)}),
            }
        }
        _ => json!({"result":{}}),
    };
    body["id"] = id;
    body["jsonrpc"] = json!("2.0");
    let mut response = Json(body).into_response();
    if method == "initialize" {
        response
            .headers_mut()
            .insert("mcp-session-id", "cost-fixture-session".parse().unwrap());
    }
    response
}

async fn http_downstream() -> (Downstream, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/mcp", post(http_fixture)))
            .await
            .unwrap();
    });
    (Downstream::Http { url }, task)
}

fn stdio_downstream() -> Downstream {
    Downstream::Stdio {
        program: "python3".into(),
        args: vec![format!(
            "{}/tests/fixtures/cost_stdio.py",
            env!("CARGO_MANIFEST_DIR")
        )],
    }
}

async fn app(downstream: Downstream, cost: CostAttributor) -> Router {
    app_with_exporter(downstream, cost, InMemorySpanExporter::default()).await
}

async fn app_with_exporter(
    downstream: Downstream,
    cost: CostAttributor,
    exporter: InMemorySpanExporter,
) -> Router {
    let provider = SdkTracerProvider::builder()
        .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
        .with_simple_exporter(exporter)
        .build();
    build_app_with_cost(
        GatewayState {
            store: Arc::new(SqliteStore::open(":memory:").await.unwrap()),
            rate_microusd: None,
            http: HttpConfig::new("/mcp".into(), 8080).unwrap(),
            broker: BrokerConfig {
                downstream,
                timeout: Duration::from_millis(1000),
                tracer: provider.tracer("cost-test"),
            },
        },
        cost,
    )
}

async fn initialize(app: &Router) -> String {
    let (session, response) = rpc(app, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"cost-test","version":"1"}}}), &[]).await;
    assert!(response.get("result").is_some());
    let session = session.unwrap();
    rpc(
        app,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        &[],
    )
    .await;
    session
}

async fn tool(
    app: &Router,
    session: &str,
    id: u64,
    name: &str,
    identity: Option<Value>,
    headers: &[(&str, &str)],
) -> Value {
    let mut params = json!({"name":name});
    if let Some(identity) = identity {
        params["_meta"] = json!({"identity":identity});
    }
    rpc(
        app,
        Some(session),
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":params}),
        headers,
    )
    .await
    .1
}

fn token_model() -> PricingModel {
    PricingModel::Token {
        prompt_rate_per_million_micro_cents: 300_000_000,
        completion_rate_per_million_micro_cents: 1_500_000_000,
    }
}

fn source(model: PricingModel) -> Arc<InMemoryPricingConfigSource> {
    Arc::new(InMemoryPricingConfigSource::new(HashMap::from([(
        "configured-server".into(),
        model,
    )])))
}

async fn recorded(
    sink: &InMemoryCostSink,
    cost: &CostAttributor,
    count: usize,
) -> HashMap<String, CostEvent> {
    tokio::time::timeout(Duration::from_secs(2), sink.wait_for_count(count))
        .await
        .unwrap()
        .unwrap();
    cost.drain().await;
    let events = sink.events().await;
    assert_eq!(events.len(), count);
    let mut ids = HashSet::new();
    for event in &events {
        assert!(ids.insert(event.tool_call_id.clone()));
        assert_eq!(event.server_name, "configured-server");
        assert_eq!(event.tenant_id, "default");
        assert!(event.cost_micro_cents >= 0);
        assert!(event.timestamp > 0);
    }
    events
        .into_iter()
        .map(|event| (event.tool_name.clone(), event))
        .collect()
}

#[tokio::test]
async fn http_cost_events_for_every_outcome_and_identity_precedence() {
    let (log, _guard) = capture_logs();
    let (downstream, server) = http_downstream().await;
    let sink = Arc::new(InMemoryCostSink::default());
    let model = token_model();
    let cost = CostAttributor::new("configured-server", source(model.clone()), sink.clone());
    let app = app(downstream, cost.clone()).await;
    let session = initialize(&app).await;
    let headers = [
        ("x-caller-subject", "header-subject"),
        ("x-caller-email", "header@example.test"),
        ("x-caller-role", "reader"),
    ];
    let annotated = tool(
        &app,
        &session,
        2,
        "annotated",
        Some(json!({"subject":"meta-subject","email":"meta@example.test","role":"operator"})),
        &headers,
    )
    .await;
    assert_eq!(
        annotated["result"]["_meta"]["cost"]["total_micro_cents"],
        30
    );
    assert!(
        tool(&app, &session, 3, "tokens", None, &headers)
            .await
            .get("result")
            .is_some()
    );
    assert!(
        tool(
            &app,
            &session,
            4,
            "missing",
            Some(json!({"subject":""})),
            &headers
        )
        .await
        .get("result")
        .is_some()
    );
    let error = tool(&app, &session, 5, "error", None, &[]).await;
    assert_eq!(
        error["error"],
        json!({"code":-32123,"message":"original error","data":{"detail":"unchanged"}})
    );
    let hang = tool(&app, &session, 6, "hang", None, &[]).await;
    assert_eq!(
        hang["error"],
        json!({"code":-32001,"message":"Downstream request timed out"})
    );
    let tool_error = tool(&app, &session, 7, "tool_error", None, &[]).await;
    assert_eq!(tool_error["result"]["isError"], true);
    let events = recorded(&sink, &cost, 6).await;
    let annotated = &events["annotated"];
    assert_eq!(annotated.cost_micro_cents, 30);
    assert_eq!(annotated.cost_source, CostSource::Annotation);
    assert_eq!(annotated.pricing_model, None);
    assert_eq!(
        annotated.caller,
        CallerIdentity {
            subject: "meta-subject".into(),
            email: Some("meta@example.test".into()),
            role: Some("operator".into())
        }
    );
    assert_eq!(events["tokens"].cost_micro_cents, 1_050_000);
    assert_eq!(events["tokens"].pricing_model, Some(model.clone()));
    assert_eq!(
        events["tokens"].caller,
        CallerIdentity {
            subject: "header-subject".into(),
            email: Some("header@example.test".into()),
            role: Some("reader".into())
        }
    );
    for (tool, status) in [
        ("missing", CallStatus::Ok),
        ("error", CallStatus::Error),
        ("hang", CallStatus::Timeout),
    ] {
        let event = &events[tool];
        assert_eq!(event.status, status);
        assert_eq!(event.caller.subject, "anonymous");
        assert_eq!(event.cost_micro_cents, 0);
        assert_eq!(event.cost_source, CostSource::PricingModel);
        assert_eq!(event.pricing_model, Some(model.clone()));
    }
    assert_eq!(events["tool_error"].status, CallStatus::Error);
    assert_eq!(events["tool_error"].cost_micro_cents, 7);
    let output = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(output.lines().any(
        |line| line.contains("cost computation failed; recording zero cost")
            && line.contains("missing token counts for tool missing")
            && line.contains("configured-server")
    ));
    server.abort();
}

#[tokio::test]
async fn stdio_annotation_rejection_and_fixed_cost_for_all_outcomes() {
    let (log, _guard) = capture_logs();
    let sink = Arc::new(InMemoryCostSink::default());
    let model = PricingModel::Fixed {
        cost_micro_cents: 42,
    };
    let cost = CostAttributor::new("configured-server", source(model.clone()), sink.clone());
    let app = app(stdio_downstream(), cost.clone()).await;
    let session = initialize(&app).await;
    for (id, name) in [
        (2, "annotated"),
        (3, "malformed"),
        (4, "currency"),
        (5, "negative"),
    ] {
        let response = tool(
            &app,
            &session,
            id,
            name,
            Some(json!({"subject":"stdio-caller","role":"test"})),
            &[],
        )
        .await;
        assert!(response.get("result").is_some());
    }
    let error = tool(&app, &session, 6, "error", None, &[]).await;
    assert_eq!(error["error"]["code"], -32123);
    let hang = tool(&app, &session, 7, "hang", None, &[]).await;
    assert_eq!(hang["error"]["code"], -32001);
    let events = recorded(&sink, &cost, 6).await;
    assert_eq!(events["annotated"].cost_micro_cents, 30);
    assert_eq!(events["annotated"].caller.subject, "stdio-caller");
    assert_eq!(events["annotated"].pricing_model, None);
    for (tool, status) in [
        ("malformed", CallStatus::Ok),
        ("currency", CallStatus::Ok),
        ("error", CallStatus::Error),
        ("hang", CallStatus::Timeout),
    ] {
        assert_eq!(events[tool].status, status);
        assert_eq!(events[tool].cost_micro_cents, 42);
        assert_eq!(events[tool].pricing_model, Some(model.clone()));
    }
    assert_eq!(events["negative"].cost_micro_cents, 0);
    assert_eq!(events["negative"].status, CallStatus::Ok);
    assert_eq!(events["negative"].pricing_model, Some(model));
    let output = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(output.lines().any(
        |line| line.contains("ignoring invalid downstream cost annotation")
            && line.contains("unsupported currency: EUR")
            && line.contains("configured-server")
    ));
    assert!(output.lines().any(
        |line| line.contains("cost computation failed; recording zero cost")
            && line.contains("negative cost: -1")
            && line.contains("configured-server")
    ));
}

struct RejectingSink {
    attempts: AtomicUsize,
    event: Mutex<Option<CostEvent>>,
}

#[async_trait::async_trait]
impl CostSink for RejectingSink {
    async fn record(&self, event: CostEvent) -> Result<(), CostError> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        *self.event.lock().unwrap() = Some(event);
        Err(CostError::Sink("fixture refused event".into()))
    }
}

struct FailingSource;

#[async_trait::async_trait]
impl PricingConfigSource for FailingSource {
    async fn resolve(&self, _: &str) -> Result<Option<PricingModel>, CostError> {
        Err(CostError::PricingConfig("fixture unavailable".into()))
    }
}

#[tokio::test]
async fn unavailable_pricing_source_and_sink_do_not_change_tool_response() {
    let (downstream, server) = http_downstream().await;
    let sink = Arc::new(RejectingSink {
        attempts: AtomicUsize::new(0),
        event: Mutex::new(None),
    });
    let cost = CostAttributor::new("configured-server", Arc::new(FailingSource), sink.clone());
    let app = app(downstream, cost.clone()).await;
    let session = initialize(&app).await;
    let response = tool(&app, &session, 2, "missing", None, &[]).await;
    assert_eq!(response["result"]["content"][0]["text"], "missing");
    cost.drain().await;
    assert_eq!(sink.attempts.load(Ordering::SeqCst), 1);
    let event = sink.event.lock().unwrap().clone().unwrap();
    assert_eq!(event.cost_micro_cents, 0);
    assert_eq!(
        event.pricing_model,
        Some(PricingModel::Fixed {
            cost_micro_cents: 0
        })
    );
    assert_eq!(event.status, CallStatus::Ok);
    server.abort();
}

#[tokio::test]
async fn duration_cost_uses_the_exact_exported_span_timestamps() {
    let (downstream, server) = http_downstream().await;
    let sink = Arc::new(InMemoryCostSink::default());
    let model = PricingModel::Duration {
        rate_per_second_micro_cents: 1000,
    };
    let cost = CostAttributor::new("configured-server", source(model.clone()), sink.clone());
    let exporter = InMemorySpanExporter::default();
    let app = app_with_exporter(downstream, cost.clone(), exporter.clone()).await;
    let session = initialize(&app).await;
    assert!(
        tool(&app, &session, 2, "missing", None, &[])
            .await
            .get("result")
            .is_some()
    );
    let events = recorded(&sink, &cost, 1).await;
    let spans = exporter.get_finished_spans().unwrap();
    assert_eq!(spans.len(), 1);
    let span = &spans[0];
    let duration = u64::try_from(
        span.end_time
            .duration_since(span.start_time)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let timestamp = i64::try_from(
        span.end_time
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let event = &events["missing"];
    assert_eq!(event.latency_ms, duration);
    assert_eq!(event.timestamp, timestamp);
    assert_eq!(event.cost_micro_cents, i64::try_from(duration).unwrap());
    assert_eq!(event.pricing_model, Some(model));
    server.abort();
}

#[tokio::test]
async fn unexpected_tool_result_records_error_not_success() {
    let (downstream, server) = http_downstream().await;
    let sink = Arc::new(InMemoryCostSink::default());
    let exporter = InMemorySpanExporter::default();
    let cost = CostAttributor::new(
        "configured-server",
        source(PricingModel::Fixed {
            cost_micro_cents: 7,
        }),
        sink.clone(),
    );
    let app = app_with_exporter(downstream, cost.clone(), exporter.clone()).await;
    let session = initialize(&app).await;
    let response = tool(&app, &session, 2, "unexpected", None, &[]).await;
    assert_eq!(response["error"]["code"], -32603);
    assert_eq!(
        response["error"]["message"],
        "Unexpected downstream tool result"
    );
    let events = recorded(&sink, &cost, 1).await;
    assert_eq!(events["unexpected"].status, CallStatus::Error);
    assert_eq!(events["unexpected"].cost_micro_cents, 7);
    let spans = exporter.get_finished_spans().unwrap();
    assert_eq!(spans.len(), 1);
    assert!(matches!(
        spans[0].status,
        opentelemetry::trace::Status::Error { .. }
    ));
    server.abort();
}

#[tokio::test]
async fn oversized_result_returns_error_and_records_error_observations() {
    let (http, task) = http_downstream().await;
    for downstream in [http, stdio_downstream()] {
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
            .with_simple_exporter(exporter.clone())
            .build();
        let sink = Arc::new(InMemoryCostSink::default());
        let cost = CostAttributor::new(
            "configured-server",
            source(PricingModel::Fixed {
                cost_micro_cents: 42,
            }),
            sink.clone(),
        );
        let app = build_operational_app(
            GatewayState {
                store: Arc::new(SqliteStore::open(":memory:").await.unwrap()),
                rate_microusd: None,
                http: HttpConfig::new("/mcp".into(), 8080).unwrap(),
                broker: BrokerConfig {
                    downstream,
                    timeout: Duration::from_secs(3),
                    tracer: provider.tracer("payload-test"),
                },
            },
            cost.clone(),
            Operations::with_payload_limit(1024, 256, 256),
        );
        let session = initialize(&app).await;
        let response = tool(&app, &session, 2, "oversized", None, &[]).await;
        assert_eq!(
            response["error"],
            json!({
                "code": -32005,
                "message": "Downstream tool result exceeds maximum payload size"
            })
        );
        let recovered = tool(&app, &session, 3, "small", None, &[]).await;
        assert_eq!(recovered["result"]["content"][0]["text"], "small");
        let events = recorded(&sink, &cost, 2).await;
        assert_eq!(events["oversized"].status, CallStatus::Error);
        assert_eq!(events["oversized"].cost_micro_cents, 42);
        assert_eq!(events["small"].status, CallStatus::Ok);
        let spans = exporter.get_finished_spans().unwrap();
        assert_eq!(spans.len(), 2);
        assert_eq!(
            spans[0].status,
            opentelemetry::trace::Status::error(
                "Downstream tool result exceeds maximum payload size"
            )
        );
    }
    task.abort();
}

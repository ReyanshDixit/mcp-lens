#[cfg(unix)]
#[path = "fault_injection/contention.rs"]
mod contention;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use mcp_lens_core::{
    cost::{CallStatus, CostAttributor, CostEvent, InMemoryCostSink, InMemoryPricingConfigSource},
    operations::Operations,
    pricing::PricingModel,
    protocol::{BrokerConfig, Downstream, streamable_http_with_operations},
};
use opentelemetry::trace::{Status, TracerProvider};
use opentelemetry_sdk::trace::{InMemorySpanExporter, Sampler, SdkTracerProvider, SpanData};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::Command,
    time::{sleep, timeout},
};
use tower::ServiceExt;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fault_stdio.py");
const RATE: i64 = 12345;

struct Harness {
    app: Router,
    cost: CostAttributor,
    sink: Arc<InMemoryCostSink>,
    exporter: InMemorySpanExporter,
    _provider: SdkTracerProvider,
}

impl Harness {
    fn new(marker: &Path) -> Self {
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_sampler(Sampler::AlwaysOn)
            .with_simple_exporter(exporter.clone())
            .build();
        let sink = Arc::new(InMemoryCostSink::default());
        let prices = InMemoryPricingConfigSource::new(HashMap::from([(
            "fixture".into(),
            PricingModel::Fixed {
                cost_micro_cents: RATE,
            },
        )]));
        let cost = CostAttributor::new("fixture", Arc::new(prices), sink.clone());
        let service = streamable_http_with_operations(
            BrokerConfig {
                downstream: Downstream::Stdio {
                    program: "python3".into(),
                    args: vec![FIXTURE.into(), marker.display().to_string()],
                },
                tracer: provider.tracer("fault-injection"),
                timeout: Duration::from_secs(6),
            },
            cost.clone(),
            Operations::default(),
        );
        Self {
            app: Router::new().nest_service("/mcp", service),
            cost,
            sink,
            exporter,
            _provider: provider,
        }
    }

    async fn rpc(
        &self,
        session: Option<&str>,
        body: String,
    ) -> (StatusCode, Option<String>, Value) {
        let mut builder = Request::post("/mcp")
            .header("host", "localhost")
            .header("accept", "application/json, text/event-stream")
            .header("content-type", "application/json");
        if let Some(session) = session {
            builder = builder
                .header("mcp-session-id", session)
                .header("mcp-protocol-version", "2025-11-25");
        }
        let response = self
            .app
            .clone()
            .oneshot(builder.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let session = response
            .headers()
            .get("mcp-session-id")
            .map(|s| s.to_str().unwrap().to_owned());
        let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        let value = serde_json::from_str(text)
            .ok()
            .or_else(|| {
                text.lines()
                    .filter_map(|line| line.strip_prefix("data: "))
                    .find_map(|line| serde_json::from_str(line).ok())
            })
            .unwrap_or_else(|| {
                if text.is_empty() {
                    Value::Null
                } else {
                    Value::String(text.into())
                }
            });
        (status, session, value)
    }

    async fn initialize(&self) -> String {
        let (status, session, reply) = self.rpc(None, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"fault-injection","version":"1"}}}).to_string()).await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        assert!(reply.get("result").is_some(), "{reply}");
        let session = session.unwrap();
        let (status, _, _) = self
            .rpc(
                Some(&session),
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string(),
            )
            .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        session
    }

    async fn call(&self, session: &str, tool: &str) -> Value {
        let (status, _, reply) = self
            .rpc(
                Some(session),
                json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool}})
                    .to_string(),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        reply
    }

    async fn observations(&self) -> (Vec<CostEvent>, Vec<SpanData>) {
        self.cost.drain().await;
        (
            self.sink.events().await,
            self.exporter.get_finished_spans().unwrap(),
        )
    }

    async fn assert_one_error(&self, tool: &str) {
        let (events, spans) = self.observations().await;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].tool_name, tool);
        assert_eq!(events[0].status, CallStatus::Error);
        assert_eq!(spans.len(), 1);
        assert!(matches!(spans[0].status, Status::Error { .. }));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn stdio_child_crash_mid_call_returns_without_hanging() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("pid");
    let harness = Harness::new(&marker);
    let session = harness.initialize().await;
    let (reply, ()) = timeout(Duration::from_secs(3), async {
        tokio::join!(harness.call(&session, "crash"), async {
            let pid = loop {
                match std::fs::read_to_string(&marker) {
                    Ok(pid) => break pid.parse::<u32>().unwrap(),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        sleep(Duration::from_millis(5)).await
                    }
                    Err(e) => panic!("fixture marker: {e}"),
                }
            };
            assert!(pid > 1 && pid != std::process::id());
            assert!(
                Command::new("kill")
                    .args(["-KILL", &pid.to_string()])
                    .status()
                    .await
                    .unwrap()
                    .success()
            );
        })
    })
    .await
    .expect("stdio crash should complete before nominal five-second call");
    assert_eq!(reply["error"]["code"], -32000, "{reply}");
    harness.assert_one_error("crash").await;
}

#[tokio::test]
async fn malformed_requests_do_not_create_tool_observations() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::new(&dir.path().join("pid"));
    let session = harness.initialize().await;
    for payload in [
        "{".to_owned(),
        json!({"jsonrpc":"2.0","id":1,"method":123}).to_string(),
        r#"{"jsonrpc":"2.0","id":184467440737095516160,"method":"tools/list"}"#.into(),
        json!({"jsonrpc":"2.0","id":4,"method":"m".repeat(128 * 1024)}).to_string(),
    ] {
        let (status, _, reply) = harness.rpc(Some(&session), payload).await;
        assert!(
            status.is_client_error() || (status.is_success() && reply.get("error").is_some()),
            "unexpected HTTP {status}: {reply}"
        );
    }
    for method in ["nonexistent", "notifications/does-not-exist"] {
        let (status, _, reply) = harness
            .rpc(
                Some(&session),
                json!({"jsonrpc":"2.0","method":method}).to_string(),
            )
            .await;
        // Unknown notifications never receive JSON-RPC responses; strict decoders may reject them first.
        assert!(status.is_client_error() || (status == StatusCode::ACCEPTED && reply.is_null()));
    }
    let (costs, spans) = harness.observations().await;
    assert!(costs.is_empty());
    assert!(spans.is_empty());
}

#[tokio::test]
async fn oversized_stdio_tool_result_is_rejected_and_observed_once() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::new(&dir.path().join("pid"));
    let session = harness.initialize().await;
    let reply = timeout(Duration::from_secs(5), harness.call(&session, "oversized"))
        .await
        .unwrap();
    assert_eq!(reply["error"]["code"], -32005, "{reply}");
    assert_eq!(
        reply["error"]["message"],
        "Downstream tool result exceeds maximum payload size"
    );
    harness.assert_one_error("oversized").await;
}

#[tokio::test]
async fn clock_jump_preserves_call_latency_and_cost() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::new(&dir.path().join("pid"));
    let session = harness.initialize().await;
    // Advance Tokio's monotonic timers, not the OS wall clock.
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(3600)).await;
    tokio::time::resume();
    assert!(
        harness
            .call(&session, "normal")
            .await
            .get("result")
            .is_some()
    );
    let (events, spans) = harness.observations().await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].status, CallStatus::Ok);
    assert_eq!(events[0].cost_micro_cents, RATE);
    assert!(events[0].latency_ms < 6_000);
    assert_eq!(spans.len(), 1);
    let span_duration = spans[0]
        .end_time
        .duration_since(spans[0].start_time)
        .unwrap();
    assert!(span_duration < Duration::from_secs(6));
    assert_eq!(
        events[0].latency_ms,
        u64::try_from(span_duration.as_millis()).unwrap()
    );
    let end_epoch_ms = spans[0]
        .end_time
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    assert_eq!(events[0].timestamp, i64::try_from(end_epoch_ms).unwrap());
}

fn gateway() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"));
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("MCP_LENS_DOWNSTREAM_COMMAND", "python3")
        .env("MCP_LENS_DOWNSTREAM_ARGS", json!([FIXTURE]).to_string())
        .kill_on_drop(true);
    command
}

#[cfg(unix)]
#[tokio::test]
async fn readonly_db_parent_fails_startup_without_creating_files() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let db_dir = dir.path().join("readonly");
    std::fs::create_dir(&db_dir).unwrap();
    std::fs::set_permissions(&db_dir, std::fs::Permissions::from_mode(0o444)).unwrap();

    let mut command = if std::fs::metadata(dir.path()).unwrap().uid() == 0 {
        // Root bypasses Unix mode bits. Run a copy readable/executable by nobody.
        let executable = dir.path().join("gateway");
        std::fs::copy(env!("CARGO_BIN_EXE_mcp-lens-gateway"), &executable).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut command = Command::new(executable);
        command.uid(65534).gid(65534);
        command.env_clear().kill_on_drop(true);
        command.env("MCP_LENS_DOWNSTREAM_COMMAND", "python3");
        command
    } else {
        gateway()
    };
    let outcome = timeout(
        Duration::from_secs(5),
        command
            .current_dir(dir.path())
            .env("MCP_LENS_DB_PATH", db_dir.join("test.db"))
            .output(),
    )
    .await;
    // Restore traversal before checking the contents or cleaning up.
    std::fs::set_permissions(&db_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let output = outcome
        .expect("invalid storage must fail before listening")
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("storage.db_path") || error.contains("MCP_LENS_DB_PATH"),
        "{error}"
    );
    assert!(std::fs::read_dir(&db_dir).unwrap().next().is_none());
    assert!(!dir.path().join("mcp-lens.db").exists());
}

#[tokio::test]
async fn slowloris_incomplete_headers_hit_deadline_without_blocking_health() {
    let dir = tempfile::tempdir().unwrap();
    let reservation = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = reservation.local_addr().unwrap();
    drop(reservation);
    let mut gateway = gateway()
        .current_dir(dir.path())
        .env("MCP_LENS_DB_PATH", ":memory:")
        .env("MCP_LENS_PORT", address.port().to_string())
        .env("MCP_LENS_HTTP_HEADER_TIMEOUT_MS", "100")
        .spawn()
        .unwrap();

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(300))
        .build()
        .unwrap();
    let url = format!("http://{address}/healthz");
    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(response) = client.get(&url).send().await {
                assert_eq!(response.status(), StatusCode::OK);
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("gateway startup");

    let mut socket = TcpStream::connect(address).await.unwrap();
    socket
        .write_all(format!("GET /healthz HTTP/1.1\r\nHost: {address}\r\nX-Incomplete: ").as_bytes())
        .await
        .unwrap();
    assert_eq!(
        client.get(url).send().await.unwrap().status(),
        StatusCode::OK
    );
    let mut bytes = [0; 256];
    let read = timeout(Duration::from_millis(600), socket.read(&mut bytes))
        .await
        .expect("incomplete headers must hit the configured timeout");
    match read {
        Ok(0) => {}
        Ok(n) => assert!(String::from_utf8_lossy(&bytes[..n]).starts_with("HTTP/1.1 408")),
        Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::ConnectionReset),
    }
    #[cfg(unix)]
    {
        let pid = gateway.id().expect("gateway still running");
        assert!(
            Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .await
                .unwrap()
                .success()
        );
        assert!(
            timeout(Duration::from_secs(3), gateway.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
    }
    #[cfg(not(unix))]
    gateway.kill().await.unwrap();
}

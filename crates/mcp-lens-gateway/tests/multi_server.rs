mod fixture_support;

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post as axum_post,
};
use mcp_lens_core::cost::CallStatus;
use mcp_lens_storage_sqlite::{CostEventFilter, SqliteStore};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
#[cfg(unix)]
use tokio::time::timeout;
use tokio::{
    process::{Child, Command},
    task::JoinHandle,
    time::{Instant, sleep},
};

static STARTUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
struct HttpFixture {
    next: AtomicU64,
    sessions: Mutex<HashSet<String>>,
    hanging_call_entered: AtomicBool,
}

async fn http_mcp(
    State(fixture): State<Arc<HttpFixture>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let method = payload["method"].as_str().unwrap();
    let session = if method == "initialize" {
        let session = format!(
            "downstream-{}",
            fixture.next.fetch_add(1, Ordering::Relaxed)
        );
        fixture.sessions.lock().unwrap().insert(session.clone());
        session
    } else {
        let session = headers["mcp-session-id"].to_str().unwrap().to_owned();
        assert!(fixture.sessions.lock().unwrap().contains(&session));
        session
    };
    if payload.get("id").is_none() {
        return StatusCode::ACCEPTED.into_response();
    }
    let result = match method {
        "initialize" => json!({
            "protocolVersion":payload["params"]["protocolVersion"],
            "capabilities":{"tools":{}},
            "serverInfo":{"name":"db-fixture","version":"1"}
        }),
        "tools/list" => json!({"tools":[{"name":"db_query","inputSchema":{"type":"object"}}]}),
        "tools/call" => {
            if payload["params"]["name"] == "hang" {
                fixture.hanging_call_entered.store(true, Ordering::Release);
                std::future::pending::<()>().await;
            }
            if payload["params"]["name"] == "error" {
                return Json(json!({"jsonrpc":"2.0","id":payload["id"],"error":{"code":-32123,"message":"original error"}})).into_response();
            }
            assert_eq!(payload["params"]["name"], "db_query");
            assert_eq!(
                headers["traceparent"],
                payload["params"]["_meta"]["traceparent"].as_str().unwrap()
            );
            json!({"content":[{"type":"text","text":"db-fixture:db_query"}]})
        }
        _ => json!({}),
    };
    let mut response =
        Json(json!({"jsonrpc":"2.0","id":payload["id"],"result":result})).into_response();
    if method == "initialize" {
        response
            .headers_mut()
            .insert("mcp-session-id", session.parse().unwrap());
    }
    response
}

struct FixtureServer {
    endpoint: String,
    traces: String,
    #[cfg(unix)]
    state: Arc<HttpFixture>,
    task: JoinHandle<()>,
}

impl FixtureServer {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(HttpFixture::default());
        let app = Router::new()
            .route("/mcp", axum_post(http_mcp))
            .route(
                "/v1/traces",
                axum_post(|| async {
                    (
                        StatusCode::OK,
                        [("content-type", "application/x-protobuf")],
                        Vec::<u8>::new(),
                    )
                }),
            )
            .with_state(state.clone());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            endpoint: format!("http://{addr}/mcp"),
            traces: format!("http://{addr}/v1/traces"),
            #[cfg(unix)]
            state,
            task,
        }
    }
}

impl Drop for FixtureServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct GatewayProcess {
    _directory: tempfile::TempDir,
    db: PathBuf,
    #[cfg(unix)]
    marker: PathBuf,
    #[cfg(unix)]
    logs: PathBuf,
    base: String,
    client: reqwest::Client,
    child: Child,
}

impl GatewayProcess {
    async fn start(fixture: &FixtureServer, grace_ms: u64, include_unavailable: bool) -> Self {
        Self::start_configured(fixture, grace_ms, include_unavailable, false, 30000).await
    }

    async fn start_configured(
        fixture: &FixtureServer,
        grace_ms: u64,
        include_unavailable: bool,
        include_hanging_probe: bool,
        downstream_ms: u64,
    ) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("gateway.db");
        let marker = directory.path().join("hang-started");
        let logs = directory.path().join("gateway.log");
        let stdio =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/multi_server_stdio.py");
        let config = directory.path().join("mcp-lens.toml");
        let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = reserved.local_addr().unwrap().port();
        let mut file = format!(
            r#"
[listener]
port = {port}
[storage]
db_path = {db}
retention_days = 0
[observability]
otlp_endpoint = {traces}
[shutdown]
grace_ms = {grace_ms}
[timeout]
downstream_ms = {downstream_ms}
[[servers]]
name = "fs"
transport = "stdio"
command = "python3"
args = [{stdio}, "fs-fixture", "fs_read", {marker}]
[[servers]]
name = "db"
transport = "http"
url = {endpoint}
[[pricing]]
server = "fs"
model = "fixed"
cost_micro_cents = 100000
[[pricing]]
server = "db"
model = "fixed"
cost_micro_cents = 200000
"#,
            db = serde_json::to_string(&db).unwrap(),
            traces = serde_json::to_string(&fixture.traces).unwrap(),
            stdio = serde_json::to_string(&stdio).unwrap(),
            marker = serde_json::to_string(&marker).unwrap(),
            endpoint = serde_json::to_string(&fixture.endpoint).unwrap()
        );
        if include_unavailable {
            let not_found = directory.path().join("absent-executable");
            file.push_str(&format!(
                r#"
[[servers]]
name = "broken"
transport = "stdio"
command = {command}
[[servers]]
name = "off"
transport = "stdio"
command = {command}
enabled = false
"#,
                command = serde_json::to_string(&not_found).unwrap()
            ));
        }
        if include_hanging_probe {
            let script =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hanging_initialize.py");
            let probe_marker = directory.path().join("probe-pids");
            file.push_str(&format!(
                r#"
[[servers]]
name = "hanging"
transport = "stdio"
command = "python3"
args = [{script}, {marker}]
"#,
                script = serde_json::to_string(&script).unwrap(),
                marker = serde_json::to_string(&probe_marker).unwrap()
            ));
        }
        std::fs::write(&config, file).unwrap();
        let output = std::fs::File::create(&logs).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"));
        fixture_support::isolated_fixture_env(&mut command)
            .current_dir(directory.path())
            .env("MCP_LENS_LOG_FORMAT", "json")
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .kill_on_drop(true)
            .arg("--config")
            .arg(config);
        drop(reserved);
        let mut child = command.spawn().unwrap();
        let base = format!("http://127.0.0.1:{port}");
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(response) = client.get(format!("{base}/readyz")).send().await
                && response.status().is_success()
            {
                break;
            }
            if let Some(status) = child.try_wait().unwrap() {
                panic!(
                    "gateway exited before ready ({status}): {}",
                    std::fs::read_to_string(&logs)
                        .unwrap_or_else(|error| format!("could not read fixture log: {error}"))
                );
            }
            assert!(Instant::now() < deadline, "gateway did not become ready");
            sleep(Duration::from_millis(10)).await;
        }
        Self {
            _directory: directory,
            db,
            #[cfg(unix)]
            marker,
            #[cfg(unix)]
            logs,
            base,
            client,
            child,
        }
    }

    async fn post(&self, path: &str, session: Option<&str>, payload: Value) -> reqwest::Response {
        post(
            &self.client,
            format!("{}{path}", self.base),
            session,
            payload,
        )
        .await
        .unwrap()
    }

    async fn init(&self, path: &str, expected_server: &str) -> String {
        let payload = initialize();
        let response = self.post(path, None, payload).await;
        assert!(
            response.status().is_success(),
            "initialize {path}: {}",
            response.status()
        );
        let session = response.headers()["mcp-session-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let result = rpc_response(response).await;
        assert_eq!(
            result["result"]["serverInfo"]["name"], expected_server,
            "{result}"
        );
        let response = self
            .post(
                path,
                Some(&session),
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            )
            .await;
        assert!(response.status().is_success());
        session
    }

    async fn rpc(&self, path: &str, session: &str, payload: Value) -> Value {
        let response = self.post(path, Some(session), payload).await;
        assert!(
            response.status().is_success(),
            "{path}: {}",
            response.status()
        );
        rpc_response(response).await
    }

    async fn wait_for_events(&self, number: i64) -> SqliteStore {
        let store = SqliteStore::open_with_max(&self.db, 2).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let (_, count) = store
                .list_cost_events("default", CostEventFilter::default(), 10, 0)
                .await
                .unwrap();
            assert!(count <= number, "unexpected extra cost events: {count}");
            if count == number {
                return store;
            }
            assert!(Instant::now() < deadline, "tool cost events not delivered");
            sleep(Duration::from_millis(10)).await;
        }
    }

    #[cfg(unix)]
    async fn terminate(&mut self) -> std::process::ExitStatus {
        let pid = self.child.id().unwrap();
        assert!(
            Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .await
                .unwrap()
                .success()
        );
        timeout(Duration::from_secs(5), self.child.wait())
            .await
            .expect("gateway shutdown exceeded bound")
            .unwrap()
    }
}

fn initialize() -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"multi-server-test","version":"1"}}})
}

fn list_request() -> Value {
    json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}})
}

fn call_request(tool: &str) -> Value {
    json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":tool}})
}

async fn post(
    client: &reqwest::Client,
    url: String,
    session: Option<&str>,
    payload: Value,
) -> Result<reqwest::Response, reqwest::Error> {
    let mut request = client
        .post(url)
        .header("accept", "application/json, text/event-stream")
        .json(&payload);
    if let Some(session) = session {
        request = request.header("mcp-session-id", session);
    }
    request.send().await
}

async fn rpc_response(response: reqwest::Response) -> Value {
    let text = response.text().await.unwrap();
    serde_json::from_str(&text)
        .ok()
        .or_else(|| {
            text.lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .find_map(|line| serde_json::from_str(line).ok())
        })
        .unwrap_or_else(|| panic!("unrecognized RPC response: {text}"))
}

async fn assert_span_attribution(store: &SqliteStore, expected: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let spans = store.recent_spans("default", 10).await.unwrap();
        if spans.len() >= expected {
            assert_eq!(spans.len(), expected);
            let (events, _) = store
                .list_cost_events("default", CostEventFilter::default(), 10, 0)
                .await
                .unwrap();
            for event in events {
                let span = spans
                    .iter()
                    .find(|span| {
                        event.trace_id.as_deref() == Some(span.trace_id.as_str())
                            && event.span_id.as_deref() == Some(span.span_id.as_str())
                    })
                    .unwrap();
                let attributes: Value = serde_json::from_str(&span.attributes_json).unwrap();
                assert_eq!(attributes["server.name"], event.server_name);
                assert_eq!(attributes["mcp.tool.name"], event.tool_name);
                assert_eq!(attributes["mcp.tool.call.id"], event.tool_call_id);
            }
            return;
        }
        assert!(Instant::now() < deadline, "tool spans not delivered");
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn actual_binary_routes_isolated_servers_and_partial_failure() {
    let _guard = STARTUP.lock().await;
    let fixture = FixtureServer::start().await;
    let mut gateway = GatewayProcess::start(&fixture, 30000, true).await;

    let ready = gateway
        .client
        .get(format!("{}/readyz", gateway.base))
        .send()
        .await
        .unwrap();
    assert_eq!(ready.status(), StatusCode::OK);
    let readiness: Value = ready.json().await.unwrap();
    assert_eq!(readiness["status"], "ready");
    assert_eq!(readiness["failed_checks"], json!(["downstream:broken"]));
    let servers = readiness["servers"].as_array().unwrap();
    for (name, enabled, status) in [
        ("fs", true, "up"),
        ("db", true, "up"),
        ("broken", true, "down"),
        ("off", false, "disabled"),
    ] {
        let row = servers.iter().find(|row| row["name"] == name).unwrap();
        assert_eq!(row["enabled"], enabled);
        assert_eq!(row["status"], status);
    }

    for (path, status, error) in [
        ("/mcp", StatusCode::NOT_FOUND, "multiple_servers"),
        ("/mcp/typo", StatusCode::NOT_FOUND, "unknown_server"),
        ("/mcp/off", StatusCode::NOT_FOUND, "disabled_server"),
        (
            "/mcp/broken",
            StatusCode::SERVICE_UNAVAILABLE,
            "downstream_unavailable",
        ),
    ] {
        let response = gateway.post(path, None, initialize()).await;
        assert_eq!(response.status(), status, "{path}");
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["error"], error);
        match error {
            "multiple_servers" => {
                assert_eq!(
                    body["message"],
                    "Multiple enabled servers; use a per-server path"
                );
                let names = body["servers"].as_array().unwrap();
                assert_eq!(names.len(), 3);
                for name in ["fs", "db", "broken"] {
                    assert!(names.contains(&json!(name)));
                }
            }
            "unknown_server" => {
                assert_eq!(body["server_name"], "typo");
                let names = body["servers"].as_array().unwrap();
                assert_eq!(names.len(), 4);
                for name in ["fs", "db", "broken", "off"] {
                    assert!(names.contains(&json!(name)));
                }
            }
            "disabled_server" => assert_eq!(body["server_name"], "off"),
            "downstream_unavailable" => assert_eq!(body["server_name"], "broken"),
            _ => panic!("unexpected test table error {error}"),
        }
    }

    let (fs, db) = tokio::join!(
        gateway.init("/mcp/fs", "fs-fixture"),
        gateway.init("/mcp/db", "db-fixture")
    );
    assert_ne!(fs, db);
    for (path, token) in [("/mcp/fs", db.as_str()), ("/mcp/db", fs.as_str())] {
        let response = gateway.post(path, Some(token), list_request()).await;
        assert!(
            !response.status().is_success(),
            "cross-path session unexpectedly accepted: {path}"
        );
    }
    let (fs_list, db_list) = tokio::join!(
        gateway.rpc("/mcp/fs", &fs, list_request()),
        gateway.rpc("/mcp/db", &db, list_request())
    );
    assert_eq!(fs_list["id"], 2);
    assert_eq!(db_list["id"], 2);
    assert_eq!(fs_list["result"]["tools"][0]["name"], "fs_read");
    assert_eq!(db_list["result"]["tools"][0]["name"], "db_query");

    let (fs_call, db_call) = tokio::join!(
        gateway.rpc("/mcp/fs", &fs, call_request("fs_read")),
        gateway.rpc("/mcp/db", &db, call_request("db_query"))
    );
    assert_eq!(fs_call["id"], 3);
    assert_eq!(db_call["id"], 3);
    assert_eq!(
        fs_call["result"]["content"][0]["text"],
        "fs-fixture:fs_read"
    );
    assert_eq!(
        db_call["result"]["content"][0]["text"],
        "db-fixture:db_query"
    );
    let store = gateway.wait_for_events(2).await;
    let (events, _) = store
        .list_cost_events("default", CostEventFilter::default(), 10, 0)
        .await
        .unwrap();
    for (server, tool, cost) in [("fs", "fs_read", 100000), ("db", "db_query", 200000)] {
        let event = events
            .iter()
            .find(|event| event.server_name == server)
            .unwrap();
        assert_eq!(event.tool_name, tool);
        assert_eq!(event.cost_micro_cents, cost);
        assert_eq!(event.status, CallStatus::Ok);
    }

    let dashboard = gateway
        .client
        .get(format!("{}/servers", gateway.base))
        .send()
        .await
        .unwrap();
    assert_eq!(dashboard.status(), StatusCode::OK);
    let dashboard = dashboard.text().await.unwrap();
    for name in ["fs", "db", "broken", "off"] {
        assert!(
            dashboard.contains(&format!("<td>{name}</td>")),
            "{name} missing from server dashboard"
        );
    }
    for (server, present, absent) in [("fs", "fs_read", "db_query"), ("db", "db_query", "fs_read")]
    {
        let calls = gateway
            .client
            .get(format!("{}/calls?server={server}", gateway.base))
            .send()
            .await
            .unwrap();
        assert_eq!(calls.status(), StatusCode::OK);
        let calls = calls.text().await.unwrap();
        assert!(calls.contains(present));
        assert!(!calls.contains(absent));
    }

    #[cfg(unix)]
    {
        assert!(gateway.terminate().await.success());
        assert_span_attribution(&store, 2).await;
    }
    #[cfg(not(unix))]
    {
        assert_span_attribution(&store, 2).await;
        gateway.child.kill().await.unwrap();
    }
    store.close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn actual_binary_drains_and_cancels_calls_across_server_routes() {
    let _guard = STARTUP.lock().await;
    let fixture = FixtureServer::start().await;
    let mut gateway = GatewayProcess::start(&fixture, 73, false).await;
    let (fs, db) = tokio::join!(
        gateway.init("/mcp/fs", "fs-fixture"),
        gateway.init("/mcp/db", "db-fixture")
    );
    let completed = gateway.rpc("/mcp/db", &db, call_request("db_query")).await;
    assert_eq!(
        completed["result"]["content"][0]["text"],
        "db-fixture:db_query"
    );

    let client = gateway.client.clone();
    let url = format!("{}/mcp/fs", gateway.base);
    let pending =
        tokio::spawn(async move { post(&client, url, Some(&fs), call_request("hang")).await });
    let deadline = Instant::now() + Duration::from_secs(5);
    while !gateway.marker.exists() {
        assert!(
            Instant::now() < deadline,
            "slow call never reached downstream"
        );
        sleep(Duration::from_millis(10)).await;
    }
    let started = Instant::now();
    let status = gateway.terminate().await;
    assert_eq!(
        status.code(),
        Some(1),
        "forced shutdown must exit unsuccessfully"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    let _ = timeout(Duration::from_secs(1), pending).await.unwrap();

    let store = gateway.wait_for_events(2).await;
    let (events, _) = store
        .list_cost_events("default", CostEventFilter::default(), 10, 0)
        .await
        .unwrap();
    let ok = events
        .iter()
        .find(|event| event.server_name == "db")
        .unwrap();
    assert_eq!(ok.status, CallStatus::Ok);
    let cancelled = events
        .iter()
        .find(|event| event.server_name == "fs")
        .unwrap();
    assert_eq!(cancelled.tool_name, "hang");
    assert_eq!(cancelled.status, CallStatus::Error);
    assert_span_attribution(&store, 2).await;
    store.close().await;
}

#[tokio::test]
async fn startup_rejects_zero_enabled_and_legacy_override_with_multiple_entries() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("mcp-lens.toml");
    let db = directory.path().join("gateway.db");
    let run = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"));
        fixture_support::isolated_fixture_env(&mut command)
            .current_dir(directory.path())
            .kill_on_drop(true)
            .arg("--config")
            .arg(&config);
        command
    };
    std::fs::write(&config, "[storage]\ndb_path='gateway.db'\n[[servers]]\nname='off'\ntransport='stdio'\ncommand='python3'\nenabled=false").unwrap();
    let output = run().output().await.unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no enabled server"));
    assert!(!db.exists());
    std::fs::write(&config, "[storage]\ndb_path='gateway.db'\n[[servers]]\nname='fs'\ntransport='stdio'\ncommand='python3'\n[[servers]]\nname='db'\ntransport='http'\nurl='http://localhost:9000/mcp'").unwrap();
    let output = run()
        .env("MCP_LENS_DOWNSTREAM_COMMAND", "python3")
        .output()
        .await
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("multi-server requires TOML"));
    assert!(!db.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn actual_binary_json_completion_logs_and_metrics_are_server_attributed() {
    let _guard = STARTUP.lock().await;
    let fixture = FixtureServer::start().await;
    let mut gateway = GatewayProcess::start(&fixture, 30000, false).await;
    let (fs, db) = tokio::join!(
        gateway.init("/mcp/fs", "fs-fixture"),
        gateway.init("/mcp/db", "db-fixture")
    );
    let (fs_call, db_call) = tokio::join!(
        gateway.rpc("/mcp/fs", &fs, call_request("fs_read")),
        gateway.rpc("/mcp/db", &db, call_request("db_query"))
    );
    assert_eq!(
        fs_call["result"]["content"][0]["text"],
        "fs-fixture:fs_read"
    );
    assert_eq!(
        db_call["result"]["content"][0]["text"],
        "db-fixture:db_query"
    );
    let store = gateway.wait_for_events(2).await;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let response = gateway
            .client
            .get(format!("{}/metrics", gateway.base))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.text().await.unwrap();
        let required = [
            "mcp_lens_tool_calls_total{server=\"fs\",tool=\"fs_read\",status=\"ok\"} 1",
            "mcp_lens_tool_calls_total{server=\"db\",tool=\"db_query\",status=\"ok\"} 1",
            "mcp_lens_cost_micro_cents_total{server=\"fs\",tool=\"fs_read\"} 100000",
            "mcp_lens_cost_micro_cents_total{server=\"db\",tool=\"db_query\"} 200000",
            "mcp_lens_request_duration_seconds_count{server=\"fs\",tool=\"fs_read\"} 1",
            "mcp_lens_request_duration_seconds_count{server=\"db\",tool=\"db_query\"} 1",
            "mcp_lens_inflight_requests 0",
        ];
        if required
            .iter()
            .all(|expected| body.lines().any(|line| line == *expected))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "missing per-server metrics:\n{body}"
        );
        sleep(Duration::from_millis(10)).await;
    }
    assert!(gateway.terminate().await.success());
    assert_span_attribution(&store, 2).await;
    store.close().await;

    let output = std::fs::read_to_string(&gateway.logs).unwrap();
    let mut completions = std::collections::BTreeMap::new();
    for line in output
        .lines()
        .filter(|line| line.contains("MCP HTTP request completed"))
    {
        let event: Value = serde_json::from_str(line).expect("expected JSON completion log line");
        assert_eq!(event["fields"]["message"], "MCP HTTP request completed");
        {
            let server = event["fields"]["server_name"]
                .as_str()
                .or_else(|| event["span"]["server_name"].as_str())
                .or_else(|| {
                    event["spans"].as_array().and_then(|spans| {
                        spans.iter().find_map(|span| span["server_name"].as_str())
                    })
                })
                .expect("completion log missing structured server_name");
            assert_eq!(event["fields"]["method"], "POST");
            let status = event["fields"]["status"].as_u64().unwrap();
            assert!((200..300).contains(&status), "{line}");
            *completions.entry(server.to_owned()).or_insert(0) += 1;
            println!("completion JSON: {line}");
        }
    }
    assert_eq!(
        completions,
        std::collections::BTreeMap::from([("fs".to_owned(), 3), ("db".to_owned(), 3)]),
        "{output}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn hanging_startup_probe_is_bounded_and_reaps_stdio_children() {
    let _guard = STARTUP.lock().await;
    let fixture = FixtureServer::start().await;
    let configured_timeout_ms = 180;
    let started = Instant::now();
    let mut gateway =
        GatewayProcess::start_configured(&fixture, 30000, false, true, configured_timeout_ms).await;
    assert!(started.elapsed() < Duration::from_millis(configured_timeout_ms + 1500));
    let readiness: Value = gateway
        .client
        .get(format!("{}/readyz", gateway.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let hanging = readiness["servers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|server| server["name"] == "hanging")
        .unwrap();
    assert_eq!(hanging["status"], "down");
    let fs = gateway.init("/mcp/fs", "fs-fixture").await;
    let completed = gateway.rpc("/mcp/fs", &fs, call_request("fs_read")).await;
    assert_eq!(
        completed["result"]["content"][0]["text"],
        "fs-fixture:fs_read"
    );
    let retry_started = Instant::now();
    let response = gateway.post("/mcp/hanging", None, initialize()).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"], "downstream_unavailable");
    assert_eq!(body["server_name"], "hanging");
    assert!(retry_started.elapsed() < Duration::from_millis(configured_timeout_ms + 350));
    let pids = std::fs::read_to_string(gateway._directory.path().join("probe-pids")).unwrap();
    assert_eq!(pids.lines().count(), 2, "expected startup and retry probes");
    let deadline = Instant::now() + Duration::from_secs(1);
    for pid in pids.lines() {
        loop {
            let alive = Command::new("kill")
                .args(["-0", pid])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .await
                .unwrap()
                .success();
            if !alive {
                break;
            }
            assert!(Instant::now() < deadline, "probe child {pid} not reaped");
            sleep(Duration::from_millis(10)).await;
        }
    }
    assert!(gateway.terminate().await.success());
}

#[cfg(unix)]
#[tokio::test]
async fn simultaneous_hanging_stdio_and_http_calls_share_one_shutdown_grace() {
    let _guard = STARTUP.lock().await;
    let fixture = FixtureServer::start().await;
    let grace_ms = 1000;
    let mut gateway = GatewayProcess::start(&fixture, grace_ms, false).await;
    let (fs, db) = tokio::join!(
        gateway.init("/mcp/fs", "fs-fixture"),
        gateway.init("/mcp/db", "db-fixture")
    );
    let spawn_pending = |server: &str, session: String| {
        let client = gateway.client.clone();
        let url = format!("{}/mcp/{server}", gateway.base);
        tokio::spawn(async move {
            match post(&client, url, Some(&session), call_request("hang")).await {
                Ok(response) => response.text().await.ok(),
                Err(_) => None,
            }
        })
    };
    let fs_pending = spawn_pending("fs", fs);
    let db_pending = spawn_pending("db", db);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !gateway.marker.exists() || !fixture.state.hanging_call_entered.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "both hanging calls must enter their downstreams"
        );
        sleep(Duration::from_millis(10)).await;
    }
    let started = Instant::now();
    assert_eq!(gateway.terminate().await.code(), Some(1));
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(grace_ms));
    assert!(
        elapsed < Duration::from_millis(grace_ms + 800),
        "shutdown exceeded one grace period plus 800ms cleanup/flush/scheduling buffer: {elapsed:?}"
    );
    println!("dual-server forced shutdown elapsed: {elapsed:?} (grace {grace_ms}ms)");
    for (server, pending) in [("fs", fs_pending), ("db", db_pending)] {
        let text = timeout(Duration::from_secs(1), pending)
            .await
            .unwrap()
            .unwrap();
        if let Some(text) = text {
            if let Ok(response) = serde_json::from_str::<Value>(&text) {
                assert_eq!(response["error"]["code"], -32003, "{server}: {response}");
                println!("{server} cancellation: {response}");
                continue;
            }
            let mut replies = Vec::new();
            for line in text.lines() {
                if let Some(data) = line.strip_prefix("data:") {
                    let data = data.trim();
                    if !data.is_empty() {
                        replies.push(
                            serde_json::from_str::<Value>(data)
                                .unwrap_or_else(|_| panic!("{server}: invalid SSE data {data:?}")),
                        );
                    }
                } else {
                    assert!(
                        line.is_empty()
                            || line.starts_with(':')
                            || line.starts_with("id:")
                            || line.starts_with("event:")
                            || line.starts_with("retry:"),
                        "{server}: unexpected shutdown body {text:?}"
                    );
                }
            }
            for response in &replies {
                assert_eq!(response["error"]["code"], -32003, "{server}: {response}");
            }
            assert!(
                replies.len() <= 1,
                "{server}: duplicate cancellation replies"
            );
            if replies.is_empty() {
                println!(
                    "{server}: SSE stream closed without a JSON-RPC payload (framing: {text:?})"
                );
            }
        } else {
            println!("{server}: connection/body closed during shutdown");
        }
    }
    let store = gateway.wait_for_events(2).await;
    let (events, count) = store
        .list_cost_events("default", CostEventFilter::default(), 10, 0)
        .await
        .unwrap();
    assert_eq!(count, 2);
    for server in ["fs", "db"] {
        let event = events
            .iter()
            .find(|event| event.server_name == server)
            .unwrap();
        assert_eq!(event.tool_name, "hang");
        assert_eq!(event.status, CallStatus::Error);
    }
    assert_span_attribution(&store, 2).await;
    store.close().await;
}

#[tokio::test]
async fn historical_non_slug_sqlite_server_is_rendered_on_dashboard() {
    let _guard = STARTUP.lock().await;
    let fixture = FixtureServer::start().await;
    let mut gateway = GatewayProcess::start(&fixture, 30000, false).await;
    let store = SqliteStore::open_with_max(&gateway.db, 2).await.unwrap();
    sqlx::query(
        "INSERT INTO server_config (name, transport, url, enabled) VALUES (?, 'http', ?, 0)",
    )
    .bind("legacy/path name.v0")
    .bind("http://localhost:9000/mcp")
    .execute(store.pool())
    .await
    .unwrap();
    let response = gateway
        .client
        .get(format!("{}/servers", gateway.base))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = response.text().await.unwrap();
    assert!(html.contains("<td>legacy/path name.v0</td>"));
    assert!(html.contains("http://localhost:9000"));
    assert!(!html.contains("http://localhost:9000/mcp"));
    store.close().await;
    #[cfg(unix)]
    assert!(gateway.terminate().await.success());
    #[cfg(not(unix))]
    gateway.child.kill().await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn json_completion_log_includes_server_for_downstream_rpc_error() {
    let _guard = STARTUP.lock().await;
    let fixture = FixtureServer::start().await;
    let mut gateway = GatewayProcess::start(&fixture, 30000, false).await;
    let session = gateway.init("/mcp/db", "db-fixture").await;
    let result = gateway
        .rpc("/mcp/db", &session, call_request("error"))
        .await;
    assert_eq!(result["error"]["code"], -32123);
    assert_eq!(result["error"]["message"], "original error");
    let store = gateway.wait_for_events(1).await;
    let (events, count) = store
        .list_cost_events("default", CostEventFilter::default(), 10, 0)
        .await
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(events[0].server_name, "db");
    assert_eq!(events[0].status, CallStatus::Error);
    assert!(gateway.terminate().await.success());
    assert_span_attribution(&store, 1).await;
    store.close().await;
    let output = std::fs::read_to_string(&gateway.logs).unwrap();
    let completions: Vec<Value> = output
        .lines()
        .filter(|line| line.contains("MCP HTTP request completed"))
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(completions.len(), 3, "{output}");
    for event in &completions {
        let server = event["fields"]["server_name"]
            .as_str()
            .or_else(|| event["span"]["server_name"].as_str())
            .or_else(|| {
                event["spans"]
                    .as_array()
                    .and_then(|spans| spans.iter().find_map(|span| span["server_name"].as_str()))
            });
        assert_eq!(server, Some("db"), "{event}");
        assert_eq!(event["fields"]["method"], "POST");
    }
    println!("RPC error completion JSON: {}", completions[2]);
}

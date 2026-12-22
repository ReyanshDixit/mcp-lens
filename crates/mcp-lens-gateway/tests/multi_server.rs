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
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    process::{Child, Command},
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

static STARTUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
struct HttpFixture {
    next: AtomicU64,
    sessions: Mutex<HashSet<String>>,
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
    task: JoinHandle<()>,
}

impl FixtureServer {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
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
            .with_state(Arc::new(HttpFixture::default()));
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            endpoint: format!("http://{addr}/mcp"),
            traces: format!("http://{addr}/v1/traces"),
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
    marker: PathBuf,
    base: String,
    client: reqwest::Client,
    child: Child,
}

impl GatewayProcess {
    async fn start(fixture: &FixtureServer, grace_ms: u64, include_unavailable: bool) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("gateway.db");
        let marker = directory.path().join("hang-started");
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
downstream_ms = 30000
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
        std::fs::write(&config, file).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"));
        command
            .current_dir(directory.path())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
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
            assert!(
                child.try_wait().unwrap().is_none(),
                "gateway exited before ready"
            );
            assert!(Instant::now() < deadline, "gateway did not become ready");
            sleep(Duration::from_millis(10)).await;
        }
        Self {
            _directory: directory,
            db,
            marker,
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
        command
            .current_dir(directory.path())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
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

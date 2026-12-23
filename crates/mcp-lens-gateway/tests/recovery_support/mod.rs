use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    process::{Child, Command},
    sync::watch,
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

pub struct FixtureState {
    next: AtomicU64,
    sessions: Mutex<HashSet<String>>,
    pub completed: Mutex<BTreeSet<String>>,
    pub held: Mutex<BTreeSet<String>>,
    pub release: watch::Sender<bool>,
}

async fn mcp(
    State(state): State<Arc<FixtureState>>,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    let method = request["method"].as_str().unwrap();
    if method == "initialize" {
        let session = format!("recovery-{}", state.next.fetch_add(1, Ordering::Relaxed));
        state.sessions.lock().unwrap().insert(session.clone());
        let mut response = Json(json!({
            "jsonrpc":"2.0",
            "id":request["id"],
            "result":{
                "protocolVersion":request["params"]["protocolVersion"],
                "capabilities":{"tools":{}},
                "serverInfo":{"name":"recovery-fixture","version":"1"}
            }
        }))
        .into_response();
        response
            .headers_mut()
            .insert("mcp-session-id", session.parse().unwrap());
        return response;
    }
    let session = headers["mcp-session-id"].to_str().unwrap();
    assert!(state.sessions.lock().unwrap().contains(session));
    if request.get("id").is_none() {
        return StatusCode::ACCEPTED.into_response();
    }
    let result = if method == "tools/call" {
        let case = request["params"]["arguments"]["case"]
            .as_str()
            .unwrap()
            .to_owned();
        match request["params"]["name"].as_str().unwrap() {
            "hold" => {
                let mut released = state.release.subscribe();
                assert!(state.held.lock().unwrap().insert(case.clone()));
                released.wait_for(|value| *value).await.unwrap();
            }
            "echo" => {
                assert!(state.completed.lock().unwrap().insert(case.clone()));
            }
            other => panic!("unexpected fixture tool {other}"),
        }
        json!({"content":[{"type":"text","text":case}]})
    } else {
        json!({})
    };
    Json(json!({"jsonrpc":"2.0","id":request["id"],"result":result})).into_response()
}

pub struct Fixture {
    endpoint: String,
    traces: String,
    pub state: Arc<FixtureState>,
    task: JoinHandle<()>,
}

impl Fixture {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (release, _) = watch::channel(false);
        let state = Arc::new(FixtureState {
            next: AtomicU64::new(0),
            sessions: Mutex::new(HashSet::new()),
            completed: Mutex::new(BTreeSet::new()),
            held: Mutex::new(BTreeSet::new()),
            release,
        });
        let app = Router::new()
            .route("/mcp", post(mcp))
            .route(
                "/v1/traces",
                post(|| async {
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
            endpoint: format!("http://{address}/mcp"),
            traces: format!("http://{address}/v1/traces"),
            state,
            task,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.state.release.send_replace(true);
        self.task.abort();
    }
}

pub struct Gateway {
    pub base: String,
    pub client: reqwest::Client,
    pub child: Child,
}

impl Gateway {
    pub async fn start(directory: &Path, db: &Path, fixture: &Fixture) -> Self {
        let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = reserved.local_addr().unwrap().port();
        let config = directory.join("gateway.toml");
        std::fs::write(
            &config,
            format!(
                r#"
[listener]
port = {port}
[storage]
db_path = {db}
retention_days = 0
[observability]
otlp_endpoint = {traces}
[shutdown]
grace_ms = 10000
[timeout]
downstream_ms = 60000
[[servers]]
name = "fixture"
transport = "http"
url = {endpoint}
[[pricing]]
server = "fixture"
model = "fixed"
cost_micro_cents = 100000
"#,
                db = serde_json::to_string(db).unwrap(),
                traces = serde_json::to_string(&fixture.traces).unwrap(),
                endpoint = serde_json::to_string(&fixture.endpoint).unwrap(),
            ),
        )
        .unwrap();
        let output = std::fs::File::create(directory.join("gateway.log")).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"));
        command
            .current_dir(directory)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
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
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Ok(Ok(response)) = timeout(
                Duration::from_secs(1),
                client.get(format!("{base}/readyz")).send(),
            )
            .await
                && response.status().is_success()
            {
                break;
            }
            assert!(
                child.try_wait().unwrap().is_none(),
                "gateway exited before ready: {}",
                std::fs::read_to_string(directory.join("gateway.log")).unwrap_or_default()
            );
            assert!(Instant::now() < deadline, "gateway startup exceeded bound");
            sleep(Duration::from_millis(10)).await;
        }
        Self {
            base,
            client,
            child,
        }
    }

    pub async fn terminate(&mut self) {
        let pid = self.child.id().unwrap();
        assert!(
            Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .await
                .unwrap()
                .success()
        );
        let exit = timeout(Duration::from_secs(15), self.child.wait())
            .await
            .expect("gateway failed to terminate")
            .unwrap();
        assert!(exit.success(), "gateway shutdown: {exit}");
    }
}

pub async fn connect_read_only(path: &Path) -> SqliteConnection {
    SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(path).read_only(true))
        .await
        .unwrap()
}

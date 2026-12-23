use axum::{Router, http::StatusCode, routing::post};
use futures::future::join_all;
use mcp_lens_core::{cost::CallStatus, pricing::PricingModel};
use mcp_lens_storage_sqlite::{CostEventFilter, SqliteStore};
use serde_json::{Value, json};
use std::{collections::HashSet, path::Path, sync::Arc, time::Duration};
use tokio::{
    process::{Child, Command},
    sync::Barrier,
    time::{Instant, sleep, timeout},
};

struct Instance {
    child: Child,
    base: String,
    log: std::path::PathBuf,
}

impl Instance {
    async fn start(
        directory: &Path,
        database: &Path,
        name: &str,
        collector: &str,
        client: &reqwest::Client,
    ) -> Self {
        let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = reserved.local_addr().unwrap().port();
        let log = directory.join(format!("{name}.log"));
        let output = std::fs::File::create(&log).unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/multi_server_stdio.py");
        let args = json!([
            fixture,
            name,
            "echo",
            directory.join(format!("{name}.marker"))
        ]);
        let mut command = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"));
        command
            .current_dir(directory)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("MCP_LENS_PORT", port.to_string())
            .env("MCP_LENS_DB_PATH", database)
            .env("MCP_LENS_DOWNSTREAM_COMMAND", "python3")
            .env("MCP_LENS_DOWNSTREAM_ARGS", args.to_string())
            .env("MCP_LENS_SERVER_NAME", name)
            .env("MCP_LENS_RETENTION_DAYS", "0")
            .env("MCP_LENS_LOG_FORMAT", "json")
            .env("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", collector)
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .kill_on_drop(true);
        drop(reserved);
        let mut child = command.spawn().unwrap();
        let base = format!("http://127.0.0.1:{port}");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(response) = client.get(format!("{base}/readyz")).send().await
                && response.status().is_success()
            {
                let body: Value = response.json().await.unwrap();
                assert!(
                    body["servers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|server| server["name"] == name && server["status"] == "up")
                );
                break;
            }
            assert!(
                child.try_wait().unwrap().is_none(),
                "{} exited early: {}",
                name,
                std::fs::read_to_string(&log).unwrap()
            );
            assert!(Instant::now() < deadline, "{name} startup exceeded bound");
            sleep(Duration::from_millis(20)).await;
        }
        Self { child, base, log }
    }

    async fn terminate(&mut self) {
        assert!(
            Command::new("kill")
                .args(["-TERM", &self.child.id().unwrap().to_string()])
                .status()
                .await
                .unwrap()
                .success()
        );
        let status = timeout(Duration::from_secs(15), self.child.wait())
            .await
            .unwrap()
            .unwrap();
        assert!(
            status.success(),
            "child failed to drain: {}",
            std::fs::read_to_string(&self.log).unwrap()
        );
    }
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
        .map(|header| header.to_str().unwrap().to_owned());
    let text = response.text().await.unwrap();
    let value = serde_json::from_str(&text)
        .ok()
        .or_else(|| {
            text.lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .find_map(|line| serde_json::from_str(line).ok())
        })
        .unwrap_or(Value::Null);
    (session, value)
}

async fn initialize(client: &reqwest::Client, instance: &Instance, name: &str) -> String {
    let (session, response) = rpc(client, &instance.base, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"contention-test","version":"1"}}})).await;
    assert_eq!(response["result"]["serverInfo"]["name"], name);
    let session = session.unwrap();
    rpc(
        client,
        &instance.base,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    session
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_gateway_processes_share_wal_and_preserve_100_concurrent_cost_events() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("shared.db");
    let store = SqliteStore::open_with_max(&database, 2).await.unwrap();
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    for (name, amount) in [("writer-a", 100), ("writer-b", 200)] {
        store
            .seed_pricing(
                name,
                None,
                &PricingModel::Fixed {
                    cost_micro_cents: amount,
                },
                1,
            )
            .await
            .unwrap();
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let collector = format!("http://{}/v1/traces", listener.local_addr().unwrap());
    let app = Router::new().route(
        "/v1/traces",
        post(|| async {
            (
                StatusCode::OK,
                [("content-type", "application/x-protobuf")],
                Vec::<u8>::new(),
            )
        }),
    );
    let collector_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap();
    // Sequential startup prevents migration races from obscuring write contention.
    let mut first =
        Instance::start(directory.path(), &database, "writer-a", &collector, &client).await;
    let mut second =
        Instance::start(directory.path(), &database, "writer-b", &collector, &client).await;
    let session_a = initialize(&client, &first, "writer-a").await;
    let session_b = initialize(&client, &second, "writer-b").await;

    let barrier = Arc::new(Barrier::new(101));
    let mut calls = Vec::new();
    for (instance, name, session) in [
        (&first, "writer-a", session_a),
        (&second, "writer-b", session_b),
    ] {
        for index in 0..50 {
            let client = client.clone();
            let barrier = barrier.clone();
            let base = instance.base.clone();
            let session = session.clone();
            calls.push(tokio::spawn(async move {
                barrier.wait().await;
                let id = index + 10;
                let (_, result) = rpc(
                    &client,
                    &base,
                    Some(&session),
                    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"echo"}}),
                )
                .await;
                assert_eq!(result["id"], id);
                assert_eq!(
                    result["result"]["content"][0]["text"],
                    format!("{name}:echo")
                );
            }));
        }
    }
    // Hold a genuine SQLite write lock while both request bursts are admitted.
    let mut lock = store.pool().begin().await.unwrap();
    sqlx::query("UPDATE tenants SET name = name WHERE id = 'default'")
        .execute(&mut *lock)
        .await
        .unwrap();
    barrier.wait().await;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let mut both_observed = true;
        for (instance, name) in [(&first, "writer-a"), (&second, "writer-b")] {
            let metrics = client
                .get(format!("{}/metrics", instance.base))
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap();
            both_observed &= metrics.contains(&format!(
                "mcp_lens_tool_calls_total{{server=\"{name}\",tool=\"echo\",status=\"ok\"}}"
            ));
        }
        if both_observed {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "both gateways must observe calls while the writer lock is held"
        );
        sleep(Duration::from_millis(10)).await;
    }
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cost_events")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(
        before, 0,
        "writer lock must prevent cost commits until released"
    );
    lock.commit().await.unwrap();
    for result in timeout(Duration::from_secs(25), join_all(calls))
        .await
        .unwrap()
    {
        result.unwrap();
    }
    tokio::join!(first.terminate(), second.terminate());
    let (events, count) = store
        .list_cost_events("default", CostEventFilter::default(), 101, 0)
        .await
        .unwrap();
    assert_eq!(count, 100);
    assert_eq!(events.len(), 100);
    assert_eq!(
        events
            .iter()
            .map(|event| &event.tool_call_id)
            .collect::<HashSet<_>>()
            .len(),
        100
    );
    for (name, amount) in [("writer-a", 100), ("writer-b", 200)] {
        let rows = events
            .iter()
            .filter(|event| event.server_name == name)
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 50);
        assert!(rows.iter().all(|event| event.status == CallStatus::Ok
            && event.cost_micro_cents == amount
            && event.tool_name == "echo"));
    }
    let spans: Vec<(String, String)> = sqlx::query_as("SELECT trace_id, span_id FROM spans")
        .fetch_all(store.pool())
        .await
        .unwrap();
    let spans: HashSet<_> = spans.into_iter().collect();
    assert_eq!(spans.len(), 100);
    assert!(events.iter().all(|event| spans.contains(&(
        event.trace_id.clone().unwrap(),
        event.span_id.clone().unwrap()
    ))));
    let retry_logs = [&first.log, &second.log]
        .into_iter()
        .map(|path| {
            std::fs::read_to_string(path)
                .unwrap()
                .matches("retrying contended cost write")
                .count()
        })
        .sum::<usize>();
    println!(
        "100 distinct cost events and correlated spans, two clean exits; retry log lines observed: {retry_logs} (zero is valid when SQLite busy timeout handles contention)"
    );
    collector_task.abort();
    store.close().await;
}

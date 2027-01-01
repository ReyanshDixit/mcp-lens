mod fixture_support;

use mcp_lens_core::{cost::CallStatus, pricing::PricingModel};
use mcp_lens_storage_sqlite::{CostEventFilter, SqliteStore};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::{
    process::Command,
    time::{Instant, sleep},
};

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

static STARTUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn run_configured_gateway(
    from_toml: bool,
    sampling_ratio: f64,
    non_loopback_ack: Option<bool>,
) {
    let _guard = STARTUP.lock().await;
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("gateway.db");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cost_stdio.py");
    let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = reserved.local_addr().unwrap().port();
    let mut command = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"));
    fixture_support::isolated_fixture_env(&mut command)
        .current_dir(directory.path())
        .kill_on_drop(true)
        .env(
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
            "http://127.0.0.1:1/v1/traces",
        );
    let logfile = directory.path().join("gateway.log");
    let log = std::fs::File::create(&logfile).unwrap();
    command.stdout(log.try_clone().unwrap()).stderr(log);
    if let Some(acknowledged) = non_loopback_ack {
        command.env("MCP_LENS_HOST", "0.0.0.0").env(
            "MCP_LENS_TRUSTED_INGRESS_ACKNOWLEDGED",
            acknowledged.to_string(),
        );
    }
    let model = PricingModel::Fixed {
        cost_micro_cents: 100_000,
    };
    if from_toml {
        let config = directory.path().join("gateway.toml");
        std::fs::write(
            &config,
            format!(
                r#"
[listener]
port = {port}
[observability]
sampling_ratio = {sampling_ratio}
[storage]
db_path = {db}
retention_days = 0
[[servers]]
name = "fixture"
transport = "stdio"
command = "python3"
args = [{fixture}, "synthetic-argv-token"]
[[servers]]
name = "disabled-remote"
transport = "http"
url = "https://synthetic-user:synthetic-password@example.test/synthetic-path?token=synthetic-query#synthetic-fragment"
enabled = false
[[servers]]
name = "disabled-malformed"
transport = "http"
url = 'https://synthetic-backslash\@example.test/path'
enabled = false
[[pricing]]
server = "fixture"
model = "fixed"
cost_micro_cents = 100000
"#,
                db = serde_json::to_string(&db).unwrap(),
                fixture = serde_json::to_string(&fixture).unwrap()
            ),
        )
        .unwrap();
        command.arg("--config").arg(config);
    } else {
        let store = SqliteStore::open_with_max(&db, 2).await.unwrap();
        store
            .seed_pricing("fixture", None, &model, 1_700_000_000_000)
            .await
            .unwrap();
        store.close().await;
        command
            .env("MCP_LENS_PORT", port.to_string())
            .env("MCP_LENS_DB_PATH", &db)
            .env("MCP_LENS_DOWNSTREAM_COMMAND", "python3")
            .env(
                "MCP_LENS_DOWNSTREAM_ARGS",
                serde_json::to_string(&[
                    fixture.to_string_lossy().as_ref(),
                    "synthetic-argv-token",
                ])
                .unwrap(),
            )
            .env("MCP_LENS_SERVER_NAME", "fixture")
            .env("MCP_LENS_LOG_FORMAT", "text")
            .env("MCP_LENS_RETENTION_DAYS", "0");
    }
    drop(reserved);
    let mut child = command.spawn().unwrap();
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let base = format!("http://127.0.0.1:{port}");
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
                std::fs::read_to_string(&logfile)
                    .unwrap_or_else(|error| format!("could not read fixture log: {error}"))
            );
        }
        assert!(Instant::now() < deadline, "gateway did not become ready");
        sleep(Duration::from_millis(10)).await;
    }
    let url = format!("{base}/mcp");
    let (session, result) = rpc(&client, &url, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"config-test","version":"1"}}})).await;
    assert!(result["result"]["capabilities"]["tools"].is_object());
    let session = session.unwrap();
    rpc(
        &client,
        &url,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    let (_, result) = rpc(
        &client,
        &url,
        Some(&session),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"missing"}}),
    )
    .await;
    assert_eq!(result["result"]["content"][0]["text"], "missing");
    let store = SqliteStore::open_with_max(&db, 2).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let (events, count) = store
            .list_cost_events("default", CostEventFilter::default(), 10, 0)
            .await
            .unwrap();
        if count == 1 {
            assert_eq!(events[0].server_name, "fixture");
            assert_eq!(events[0].tool_name, "missing");
            assert_eq!(events[0].status, CallStatus::Ok);
            assert_eq!(events[0].cost_micro_cents, 100_000);
            assert_eq!(events[0].pricing_model, Some(model));
            break;
        }
        assert!(Instant::now() < deadline, "cost event was not persisted");
        sleep(Duration::from_millis(10)).await;
    }
    assert!(
        store
            .list_servers()
            .await
            .unwrap()
            .iter()
            .any(|row| row.name == "fixture")
    );
    let metadata: (String, String) =
        sqlx::query_as("SELECT command,args_json FROM server_config WHERE name='fixture'")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(
        metadata,
        ("[redacted]".into(), r#"["[redacted]","[redacted]"]"#.into())
    );
    if from_toml {
        let url: String =
            sqlx::query_scalar("SELECT url FROM server_config WHERE name='disabled-remote'")
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(url, "https://example.test");
        let malformed: String =
            sqlx::query_scalar("SELECT url FROM server_config WHERE name='disabled-malformed'")
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(malformed, "<invalid URL, redacted>");
    }
    let html = client
        .get(format!("{base}/servers"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!html.contains("synthetic-"));
    assert!(html.contains("Configured (value hidden)"));
    store.close().await;
    child.kill().await.unwrap();
    let logs = std::fs::read_to_string(logfile).unwrap();
    assert!(!logs.contains("synthetic-"));
    match non_loopback_ack {
        None => assert!(!logs.contains("Non-loopback listener:")),
        Some(acknowledged) => {
            assert!(logs.contains("Non-loopback listener:"));
            assert!(logs.contains("no built-in authentication"));
            assert!(logs.contains(if acknowledged {
                "acknowledged but not verified"
            } else {
                "not acknowledged"
            }));
        }
    }
}

#[tokio::test]
async fn isolated_fixture_environment_supports_loopback_socket() {
    let mut command = Command::new("python3");
    fixture_support::isolated_fixture_env(&mut command);
    let vars: Vec<_> = command.as_std().get_envs().collect();
    assert_eq!(vars.len(), if cfg!(windows) { 2 } else { 1 });
    assert!(vars.iter().all(|(key, _)| {
        let key = key.to_string_lossy();
        key.eq_ignore_ascii_case("PATH") || cfg!(windows) && key.eq_ignore_ascii_case("SystemRoot")
    }));
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        command
            .args([
                "-c",
                "import socket; listener = socket.socket(); listener.bind(('127.0.0.1', 0)); assert listener.getsockname()[1] != 0; listener.close()",
            ])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .expect("isolated socket fixture timed out")
    .unwrap();
    assert!(
        output.status.success(),
        "isolated socket fixture exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn toml_gateway_applies_pricing_to_real_mcp_call() {
    run_configured_gateway(true, 1.0, None).await;
}

#[tokio::test]
async fn env_only_gateway_preserves_legacy_mcp_behavior() {
    run_configured_gateway(false, 1.0, None).await;
}

#[tokio::test]
async fn zero_sampling_keeps_cost_events() {
    run_configured_gateway(true, 0.0, None).await;
}

#[tokio::test]
async fn invalid_config_fails_before_database_creation_and_seed_cli_still_works() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("mcp-lens.toml");
    let db = dir.path().join("gateway.db");
    std::fs::write(
        &config,
        r#"
[storage]
db_path = "gateway.db"
[[servers]]
name = "fixture"
transport = "stdio"
command = "python3"
[[pricing]]
server = "typo"
model = "fixed"
cost_micro_cents = 1
"#,
    )
    .unwrap();
    let launch = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"));
        fixture_support::isolated_fixture_env(&mut command)
            .current_dir(dir.path())
            .kill_on_drop(true);
        command
    };
    let output = launch().output().await.unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("pricing.server"));
    assert!(!db.exists());
    std::fs::write(&config, "[storage]\ndb_path='gateway.db'").unwrap();
    let output = launch()
        .arg("seed-pricing")
        .arg("--help")
        .output()
        .await
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("deprecated"));
    let output = launch()
        .args([
            "seed-pricing",
            "--server",
            "fixture",
            "--tool",
            "*",
            "--model",
            r#"{"Fixed":{"cost_micro_cents":27}}"#,
        ])
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let store = SqliteStore::open_with_max(&db, 2).await.unwrap();
    let cache = mcp_lens_storage_sqlite::SqlitePricingConfigSource::load(&store)
        .await
        .unwrap();
    use mcp_lens_core::cost::PricingConfigSource;
    assert_eq!(
        cache.resolve("fixture").await.unwrap(),
        Some(PricingModel::Fixed {
            cost_micro_cents: 27
        })
    );
    store.close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn non_utf8_cli_argument_returns_error_without_panicking() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let output = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"))
        .arg(OsString::from_vec(vec![0xff]))
        .output()
        .await
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("CLI arguments must be valid UTF-8"));
    assert!(!stderr.contains("panicked"));
}

#[tokio::test]
async fn native_release_cli_version_and_healthcheck_help_need_no_configuration() {
    let directory = tempfile::tempdir().unwrap();
    for (args, expected) in [
        (
            vec!["--version"],
            concat!("mcp-lens-gateway ", env!("CARGO_PKG_VERSION")),
        ),
        (vec!["healthcheck", "--help"], "healthcheck"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_mcp-lens-gateway"))
            .current_dir(directory.path())
            .env_clear()
            .args(args)
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout).unwrap().contains(expected));
        assert!(output.stderr.is_empty());
    }
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn non_loopback_listener_warns_without_breaking_real_mcp_calls() {
    run_configured_gateway(true, 1.0, Some(false)).await;
    run_configured_gateway(true, 1.0, Some(true)).await;
}

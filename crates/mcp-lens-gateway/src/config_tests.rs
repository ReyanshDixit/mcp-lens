use super::config::Config;
use mcp_lens_core::{cost::PricingConfigSource, pricing::PricingModel};
use mcp_lens_storage_sqlite::{ServerConfig, SqlitePricingConfigSource, SqliteStore};
use std::path::Path;

const EXAMPLE: &str = include_str!("../../../mcp-lens.example.toml");

fn parse(value: &str) -> Config {
    toml::from_str(value).unwrap()
}

#[test]
fn example_parses_all_sections_and_pricing_variants() {
    let config = parse(EXAMPLE);
    config.validate().unwrap();
    assert_eq!(
        parse("[observability]\nhttp_rate_microusd=42")
            .observability
            .http_rate_microusd,
        Some(42)
    );
    assert_eq!(config.listener.port, 8080);
    assert_eq!(config.storage.max_connections, 8);
    assert_eq!(config.storage.retention_days, 30);
    assert_eq!(config.observability.sampling_ratio, 1.0);
    assert_eq!(config.observability.service_name, "mcp-lens");
    assert_eq!(config.shutdown.grace_ms, 30000);
    assert_eq!(config.timeout.downstream_ms, 30000);
    assert_eq!(config.servers.len(), 2);
    assert_eq!(config.active_server().unwrap().name, "local-tools");
    assert_eq!(
        config.pricing[0].model().unwrap(),
        PricingModel::Fixed {
            cost_micro_cents: 100000
        }
    );
    assert_eq!(
        config.pricing[1].model().unwrap(),
        PricingModel::Token {
            prompt_rate_per_million_micro_cents: 300000000,
            completion_rate_per_million_micro_cents: 1500000000
        }
    );
    assert_eq!(
        config.pricing[2].model().unwrap(),
        PricingModel::Duration {
            rate_per_second_micro_cents: 5000000
        }
    );
}

#[test]
fn unknown_keys_and_out_of_range_types_fail() {
    for (value, key) in [
        ("[unknown]\nx=1", "unknown"),
        ("[listener]\nprot=8080", "prot"),
        ("[storage]\nunknown=1", "unknown"),
        ("[observability]\nunknown=1", "unknown"),
        ("[shutdown]\nunknown=1", "unknown"),
        ("[timeout]\nunknown=1", "unknown"),
        (
            "[[servers]]\nname='s'\ntransport='http'\nunknown=1",
            "unknown",
        ),
        (
            "[[pricing]]\nserver='s'\nmodel='fixed'\nunknown=1",
            "unknown",
        ),
        ("[listener]\nport=65536", "65536"),
        ("[storage]\nretention_days=-1", "-1"),
    ] {
        let error = toml::from_str::<Config>(value).unwrap_err().to_string();
        assert!(error.contains(key), "{error}");
    }
}

#[test]
fn validation_names_invalid_fields() {
    for (source, expected) in [
        ("[listener]\nport=0", "listener.port"),
        ("[listener]\nmcp_path='/calls/id'", "listener.mcp_path"),
        ("[listener]\nmcp_path='/metrics'", "listener.mcp_path"),
        ("[listener]\nhost='8.8.8.8'", "listener.host"),
        (
            "[[servers]]\nname='s'\ntransport='stdio'",
            "servers[s].command",
        ),
        ("[[servers]]\nname='s'\ntransport='http'", "servers[s].url"),
        (
            "[[servers]]\nname='s'\ntransport='http'\nurl='not a URL'",
            "servers[s].url",
        ),
        (
            "[[servers]]\nname='s'\ntransport='http'\nurl='http://localhost'\ncommand='python'",
            "servers[s].command/args",
        ),
        (
            "[[servers]]\nname='s'\ntransport='stdio'\ncommand='python'\nurl='http://localhost'",
            "servers[s].url",
        ),
        (
            "[[servers]]\nname='s'\ntransport='tcp'",
            "servers[s].transport",
        ),
        (
            "[[servers]]\nname='s'\ntransport='stdio'\ncommand='python'\n[[servers]]\nname='s'\ntransport='http'\nurl='http://localhost'",
            "servers.name",
        ),
        (
            "[[pricing]]\nserver='s'\nmodel='fixed'\ncost_micro_cents=-1",
            "cost_micro_cents",
        ),
        (
            "[[pricing]]\nserver='s'\nmodel='token'\nprompt_rate_per_million_micro_cents=1",
            "completion_rate_per_million_micro_cents",
        ),
        (
            "[[pricing]]\nserver='s'\nmodel='duration'\nrate_per_second_micro_cents=-1",
            "rate_per_second_micro_cents",
        ),
        ("[[pricing]]\nserver='s'\nmodel='wat'", "pricing.model"),
        ("[observability]\nsampling_ratio=1.1", "sampling_ratio"),
        ("[observability]\nsampling_ratio=nan", "sampling_ratio"),
        ("[observability]\nlog_format='text'", "log_format"),
        (
            "[observability]\nhttp_rate_microusd=-1",
            "observability.http_rate_microusd",
        ),
        ("[shutdown]\ngrace_ms=0", "shutdown.grace_ms"),
        ("[timeout]\ndownstream_ms=0", "timeout.downstream_ms"),
        ("[storage]\nmax_connections=0", "max_connections"),
        (
            "[storage]\nretention_check_interval_secs=0",
            "retention_check_interval_secs",
        ),
    ] {
        let error = parse(source).validate().unwrap_err().to_string();
        assert!(error.contains(expected), "expected {expected}: {error}");
    }
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::default();
    config.storage.db_path = dir.path().join("missing/x.db").display().to_string();
    assert!(
        config
            .validate_storage()
            .unwrap_err()
            .to_string()
            .contains("writable parent")
    );
    config.storage.db_path = ":memory:".into();
    config.validate_storage().unwrap();
}

#[test]
fn loading_flow_and_cli_precedence() {
    let directory = tempfile::tempdir().unwrap();
    let default = directory.path().join("mcp-lens.toml");
    let selected = directory.path().join("selected.toml");
    let cli = directory.path().join("cli.toml");
    let load = |path: Option<_>, variables: &[(&str, &str)]| {
        Config::load_with(path, &default, |name| {
            Ok(variables
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned()))
        })
    };
    let defaults = load(None, &[]).unwrap();
    assert_eq!(defaults.listener.port, 8080);
    assert_eq!(defaults.storage.retention_days, 30);
    assert!(defaults.file.is_none());
    assert_eq!(
        load(None, &[("MCP_LENS_PORT", "8088")])
            .unwrap()
            .listener
            .port,
        8088
    );
    std::fs::write(
        &default,
        "[listener]\nport=9000\n[storage]\nretention_days=0",
    )
    .unwrap();
    assert_eq!(load(None, &[]).unwrap().listener.port, 9000);
    assert_eq!(load(None, &[]).unwrap().storage.retention_days, 0);
    assert_eq!(
        load(None, &[("MCP_LENS_PORT", "8088")])
            .unwrap()
            .listener
            .port,
        8088
    );
    std::fs::write(&selected, "[listener]\nport=9001").unwrap();
    std::fs::write(&cli, "[listener]\nport=9002").unwrap();
    let env = [("MCP_LENS_CONFIG", selected.to_str().unwrap())];
    assert_eq!(load(None, &env).unwrap().listener.port, 9001);
    assert_eq!(load(Some(cli.clone()), &env).unwrap().listener.port, 9002);
    assert!(load(Some(directory.path().join("absent.toml")), &[]).is_err());
    assert_eq!(
        super::parse_cli(["--config", "a.toml", "healthcheck"].map(str::to_owned))
            .unwrap()
            .0
            .unwrap(),
        Path::new("a.toml")
    );
}

#[test]
fn environment_scalar_overrides_and_legacy_aliases() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    // Legacy transport overrides require at most one TOML server entry.
    let single = EXAMPLE.split("[[servers]]").next().unwrap().to_owned()
        + "\n[[servers]]\nname='local-tools'\ntransport='stdio'\ncommand='python3'\n";
    std::fs::write(&path, single).unwrap();
    let env = [
        ("MCP_LENS_HOST", "0.0.0.0"),
        ("MCP_LENS_BIND_ADDR", "127.0.0.1"),
        ("MCP_LENS_PORT", "9876"),
        ("MCP_LENS_TRUSTED_INGRESS_ACKNOWLEDGED", "true"),
        ("MCP_LENS_PATH", "/rpc"),
        ("MCP_LENS_DATABASE", "old.db"),
        ("MCP_LENS_DB_PATH", ":memory:"),
        ("MCP_LENS_SQLITE_MAX_CONNECTIONS", "2"),
        ("MCP_LENS_RETENTION_DAYS", "3"),
        ("MCP_LENS_RETENTION_CHECK_INTERVAL_SECS", "4"),
        ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://localhost:1234"),
        (
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
            "http://localhost:1235/traces",
        ),
        ("OTEL_SERVICE_NAME", "old"),
        ("MCP_LENS_SERVICE_NAME", "custom"),
        ("MCP_LENS_SAMPLING_RATIO", "0.5"),
        ("MCP_LENS_LOG_FORMAT", "text"),
        ("MCP_LENS_SHUTDOWN_GRACE_MS", "5"),
        ("MCP_LENS_TIMEOUT_MS", "6"),
        ("MCP_LENS_DOWNSTREAM_HTTP", "http://localhost:9000/mcp"),
        ("MCP_LENS_SERVER_NAME", "legacy"),
        ("MCP_LENS_HTTP_RATE_MICROUSD", "7"),
    ];
    let config = Config::load_with(Some(path), Path::new("unused"), |key| {
        Ok(env
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, v)| (*v).to_owned()))
    })
    .unwrap();
    assert_eq!(config.listener.host, "0.0.0.0");
    assert_eq!(config.listener.port, 9876);
    assert!(config.listener.trusted_ingress_acknowledged);
    assert_eq!(config.listener.mcp_path, "/rpc");
    assert_eq!(config.storage.db_path, ":memory:");
    assert_eq!(config.storage.max_connections, 2);
    assert_eq!(config.storage.retention_days, 3);
    assert_eq!(config.storage.retention_check_interval_secs, 4);
    assert_eq!(
        config.observability.otlp_endpoint.as_deref(),
        Some("http://localhost:1235/traces")
    );
    assert_eq!(config.observability.service_name, "custom");
    assert_eq!(config.observability.sampling_ratio, 0.5);
    assert_eq!(config.observability.log_format, "pretty");
    assert_eq!(config.shutdown.grace_ms, 5);
    assert_eq!(config.timeout.downstream_ms, 6);
    assert_eq!(config.active_server().unwrap().name, "legacy");
    assert_eq!(config.observability.http_rate_microusd, Some(7));
    assert_eq!(config.servers.len(), 1);
}

#[tokio::test]
async fn registry_and_pricing_upsert_preserve_existing_rows_and_default_id() {
    let store = SqliteStore::open_with_max(":memory:", 2).await.unwrap();
    store
        .register_server(&ServerConfig {
            name: "historical".into(),
            transport: "http".into(),
            command: None,
            args_json: None,
            url: Some("http://localhost".into()),
            pricing_model_id: None,
            enabled: false,
        })
        .await
        .unwrap();
    let historical = PricingModel::Fixed {
        cost_micro_cents: 10,
    };
    store
        .seed_pricing("historical", None, &historical, 100)
        .await
        .unwrap();
    let config = parse(EXAMPLE);
    config.apply_registry(&store, 200).await.unwrap();
    let before = store.list_servers().await.unwrap();
    assert_eq!(before.len(), 3);
    assert!(before.iter().any(|s| s.name == "historical"));
    assert!(
        !before
            .iter()
            .find(|s| s.name == "remote-tools")
            .unwrap()
            .enabled
    );
    let id = before
        .iter()
        .find(|s| s.name == "local-tools")
        .unwrap()
        .pricing_model_id
        .clone()
        .unwrap();
    let source = SqlitePricingConfigSource::load(&store).await.unwrap();
    assert_eq!(
        source.resolve("historical").await.unwrap(),
        Some(historical)
    );
    assert_eq!(
        source.resolve("local-tools").await.unwrap(),
        Some(config.pricing[0].model().unwrap())
    );
    assert_eq!(
        source
            .resolve_tool("local-tools", "completion")
            .await
            .unwrap(),
        Some(config.pricing[1].model().unwrap())
    );
    assert_eq!(
        source.resolve("remote-tools").await.unwrap(),
        Some(config.pricing[2].model().unwrap())
    );
    let updated = parse(&EXAMPLE.replace("cost_micro_cents = 100000", "cost_micro_cents = 900"));
    updated.apply_registry(&store, 300).await.unwrap();
    let current = store.list_servers().await.unwrap();
    assert_eq!(
        current
            .iter()
            .find(|s| s.name == "local-tools")
            .unwrap()
            .pricing_model_id
            .as_deref(),
        Some(id.as_str())
    );
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pricing_models WHERE server_name = ? AND tool_name IS NULL",
    )
    .bind("local-tools")
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(count, 1);
    source.refresh().await.unwrap();
    assert_eq!(
        source.resolve("local-tools").await.unwrap(),
        Some(PricingModel::Fixed {
            cost_micro_cents: 900
        })
    );
    assert_eq!(
        source.resolve("historical").await.unwrap(),
        Some(PricingModel::Fixed {
            cost_micro_cents: 10
        })
    );
    let historical_update =
        parse("[[pricing]]\nserver='historical'\nmodel='fixed'\ncost_micro_cents=11");
    historical_update.apply_registry(&store, 350).await.unwrap();
    source.refresh().await.unwrap();
    assert_eq!(
        source.resolve("historical").await.unwrap(),
        Some(PricingModel::Fixed {
            cost_micro_cents: 11
        })
    );
    let mut unknown = parse("[[pricing]]\nserver='typo'\nmodel='fixed'\ncost_micro_cents=1");
    assert!(
        unknown
            .apply_registry(&store, 400)
            .await
            .unwrap_err()
            .to_string()
            .contains("pricing.server = \"typo\"")
    );
    assert_eq!(store.list_servers().await.unwrap(), current);
    unknown.storage.db_path = ":memory:".into();
    assert!(
        unknown
            .validate_new_database_pricing()
            .unwrap_err()
            .to_string()
            .contains("pricing.server")
    );
}

#[tokio::test]
async fn configured_allowed_hosts_extend_loopback_host_middleware() {
    use axum::{
        Router,
        body::Body,
        http::{Request, StatusCode},
        middleware,
        routing::get,
    };
    use tower::ServiceExt;

    let config = parse("[listener]\nallowed_hosts=['Proxy.Example', 'fixed.example:443']");
    let http = config.http().unwrap();
    let app = Router::new()
        .route("/", get(|| async { StatusCode::OK }))
        .layer(middleware::from_fn_with_state(http, super::local_host));
    for (host, expected) in [
        ("127.0.0.1:8080", StatusCode::OK),
        ("LOCALHOST:8080", StatusCode::OK),
        ("proxy.example", StatusCode::OK),
        ("PROXY.EXAMPLE:9443", StatusCode::OK),
        ("FIXED.EXAMPLE:443", StatusCode::OK),
        ("fixed.example", StatusCode::FORBIDDEN),
        ("fixed.example:9443", StatusCode::FORBIDDEN),
        ("127.0.0.1:9999", StatusCode::FORBIDDEN),
        ("proxy.example.evil", StatusCode::FORBIDDEN),
        ("proxy.example:notaport", StatusCode::FORBIDDEN),
        ("evil@proxy.example", StatusCode::FORBIDDEN),
        ("evil.example", StatusCode::FORBIDDEN),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header("host", host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{host}");
    }
    let default = Config::default().http().unwrap();
    assert!(!default.allows_host("proxy.example"));
    assert!(default.allows_host("localhost:8080"));
}

#[test]
fn allowed_hosts_environment_override_and_validation() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("gateway.toml");
    std::fs::write(&path, "[listener]\nallowed_hosts=['configured.example']").unwrap();
    let config = Config::load_with(Some(path.clone()), Path::new("unused"), |_| Ok(None)).unwrap();
    assert_eq!(config.listener.allowed_hosts, ["configured.example"]);
    let config = Config::load_with(Some(path.clone()), Path::new("unused"), |key| {
        Ok((key == "MCP_LENS_ALLOWED_HOSTS").then(|| " env.example , other.example:443 ".into()))
    })
    .unwrap();
    assert_eq!(
        config.listener.allowed_hosts,
        ["env.example", "other.example:443"]
    );
    let config = Config::load_with(Some(path), Path::new("unused"), |key| {
        Ok((key == "MCP_LENS_ALLOWED_HOSTS").then(String::new))
    })
    .unwrap();
    assert!(config.listener.allowed_hosts.is_empty());
    for host in [
        "",
        "*",
        "http://proxy.example",
        "user@proxy.example",
        "proxy.example:notaport",
        "proxy.example:65536",
    ] {
        let config = parse(&format!("[listener]\nallowed_hosts=['{host}']"));
        assert!(
            config
                .validate()
                .unwrap_err()
                .to_string()
                .contains("listener.allowed_hosts"),
            "{host}"
        );
    }
}

#[test]
fn multiple_enabled_servers_are_accepted_and_legacy_multi_config_is_rejected() {
    // Path routing accepts multiple enabled TOML servers; legacy transport overrides do not.
    let multiple = "[[servers]]\nname='a'\ntransport='stdio'\ncommand='python'\n[[servers]]\nname='b'\ntransport='http'\nurl='http://localhost'";
    let config = parse(multiple);
    config.validate().unwrap();
    assert_eq!(
        config
            .runtime_servers()
            .unwrap()
            .iter()
            .filter(|s| s.enabled)
            .count(),
        2
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, multiple).unwrap();
    let error = Config::load_with(Some(path), Path::new("unused"), |key| {
        Ok((key == "MCP_LENS_DOWNSTREAM_COMMAND").then(|| "python3".to_owned()))
    })
    .unwrap_err()
    .to_string();
    assert!(error.contains("multi-server requires TOML"));
    let empty = Config::default();
    assert!(
        empty
            .runtime_servers()
            .unwrap_err()
            .to_string()
            .contains("no enabled server")
    );
    let disabled =
        parse("[[servers]]\nname='a'\ntransport='stdio'\ncommand='python'\nenabled=false");
    assert!(
        disabled
            .runtime_servers()
            .unwrap_err()
            .to_string()
            .contains("no enabled server")
    );
}

#[test]
fn server_names_require_path_safe_slugs() {
    let longest = "a".repeat(64);
    let overly_long = "a".repeat(65);
    let config_for = |name: &str| {
        parse(&format!(
            "[[servers]]\nname={}\ntransport='stdio'\ncommand='python3'",
            serde_json::to_string(name).unwrap()
        ))
    };
    for valid in [
        "fs",
        "db-primary_1",
        "Z_9",
        "_internal",
        "_other",
        "9",
        longest.as_str(),
    ] {
        config_for(valid).validate().unwrap();
    }
    for invalid_name in [
        "fs/read",
        "two words",
        "",
        "-bad",
        "<overflow>",
        "db.test",
        "db%2F",
        "non\u{00e9}",
        overly_long.as_str(),
    ] {
        let error = config_for(invalid_name).validate().unwrap_err().to_string();
        assert!(error.contains("servers.name"), "{error}");
        assert!(error.contains(&format!("{invalid_name:?}")), "{error}");
        assert!(error.contains("1 to 64 ASCII alphanumeric, hyphen or underscore characters, not beginning with a hyphen"), "{error}");
    }
    let dir = tempfile::tempdir().unwrap();
    let implicit = dir.path().join("absent.toml");
    let error = Config::load_with(None, &implicit, |key| {
        Ok(match key {
            "MCP_LENS_DOWNSTREAM_COMMAND" => Some("python3".to_owned()),
            "MCP_LENS_SERVER_NAME" => Some("legacy/path".to_owned()),
            _ => None,
        })
    })
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("servers.name") && error.contains("legacy/path"),
        "{error}"
    );
}

#[test]
fn admission_limits_config_defaults_and_overrides() {
    let defaults = Config::default();
    assert_eq!(defaults.limits.max_inflight, 1024);
    assert_eq!(defaults.limits.max_inflight_per_server, 256);
    let example = parse(EXAMPLE);
    assert_eq!(example.limits.max_inflight, 1024);
    assert_eq!(example.limits.max_inflight_per_server, 256);
    let parsed = parse("[limits]\nmax_inflight=10\nmax_inflight_per_server=4");
    parsed.validate().unwrap();
    assert_eq!(
        (
            parsed.limits.max_inflight,
            parsed.limits.max_inflight_per_server
        ),
        (10, 4)
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("limits.toml");
    std::fs::write(
        &path,
        "[limits]\nmax_inflight=10\nmax_inflight_per_server=4",
    )
    .unwrap();
    let config = Config::load_with(Some(path), Path::new("unused"), |key| {
        Ok(match key {
            "MCP_LENS_MAX_INFLIGHT" => Some("20".into()),
            "MCP_LENS_MAX_INFLIGHT_PER_SERVER" => Some("8".into()),
            _ => None,
        })
    })
    .unwrap();
    assert_eq!(
        (
            config.limits.max_inflight,
            config.limits.max_inflight_per_server
        ),
        (20, 8)
    );
}

#[test]
fn admission_limits_config_rejects_invalid_values() {
    for (source, expected) in [
        ("[limits]\nmax_inflight=0", "limits.max_inflight"),
        (
            "[limits]\nmax_inflight_per_server=0",
            "limits.max_inflight_per_server",
        ),
    ] {
        let error = parse(source).validate().unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
    for source in [
        "[limits]\nunknown=1",
        "[limits]\nmax_inflight=-1",
        "[limits]\nmax_inflight_per_server=-1",
        "[limits]\nmax_inflight='wrong'",
    ] {
        assert!(toml::from_str::<Config>(source).is_err(), "{source}");
    }
    let dir = tempfile::tempdir().unwrap();
    let implicit = dir.path().join("absent.toml");
    for (key, field) in [
        ("MCP_LENS_MAX_INFLIGHT", "limits.max_inflight"),
        (
            "MCP_LENS_MAX_INFLIGHT_PER_SERVER",
            "limits.max_inflight_per_server",
        ),
    ] {
        for (value, expected) in [("0", field), ("-1", key), ("wrong", key)] {
            let error = Config::load_with(None, &implicit, |name| {
                Ok((name == key).then(|| value.to_owned()))
            })
            .unwrap_err()
            .to_string();
            assert!(error.contains(expected), "{error}");
        }
    }
}

#[test]
fn payload_limit_config_default_override_and_validation() {
    assert_eq!(Config::default().limits.max_payload_bytes, 10 * 1024 * 1024);
    assert_eq!(parse(EXAMPLE).limits.max_payload_bytes, 10 * 1024 * 1024);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("payload.toml");
    std::fs::write(&path, "[limits]\nmax_payload_bytes=512").unwrap();
    let config = Config::load_with(Some(path.clone()), Path::new("unused"), |_| Ok(None)).unwrap();
    assert_eq!(config.limits.max_payload_bytes, 512);
    let config = Config::load_with(Some(path.clone()), Path::new("unused"), |key| {
        Ok((key == "MCP_LENS_MAX_PAYLOAD_BYTES").then(|| "256".into()))
    })
    .unwrap();
    assert_eq!(config.limits.max_payload_bytes, 256);
    let error = Config::load_with(Some(path), Path::new("unused"), |key| {
        Ok((key == "MCP_LENS_MAX_PAYLOAD_BYTES").then(|| "0".into()))
    })
    .unwrap_err();
    assert!(error.to_string().contains("limits.max_payload_bytes"));
    assert!(parse("[limits]\nmax_payload_bytes=0").validate().is_err());
    assert!(toml::from_str::<Config>("[limits]\nmax_payload_bytes=-1").is_err());
}

#[test]
fn header_read_timeout_defaults_overrides_and_rejects_zero() {
    assert_eq!(Config::default().timeout.http_header_ms, 30_000);
    assert_eq!(parse(EXAMPLE).timeout.http_header_ms, 30_000);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("mcp-lens.toml");
    std::fs::write(&path, "[timeout]\nhttp_header_ms=123").unwrap();
    let from_file = Config::load_with(Some(path.clone()), directory.path(), |_| Ok(None)).unwrap();
    assert_eq!(from_file.timeout.http_header_ms, 123);
    from_file.validate().unwrap();
    let from_environment = Config::load_with(Some(path), directory.path(), |key| {
        Ok((key == "MCP_LENS_HTTP_HEADER_TIMEOUT_MS").then(|| "79".to_owned()))
    })
    .unwrap();
    assert_eq!(from_environment.timeout.http_header_ms, 79);
    from_environment.validate().unwrap();
    assert!(
        parse("[timeout]\nhttp_header_ms=0")
            .validate()
            .unwrap_err()
            .to_string()
            .contains("timeout.http_header_ms")
    );
}

#[test]
fn malformed_legacy_arguments_never_echo_values() {
    const MARKER: &str = "synthetic-redaction-marker";
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("empty.toml");
    std::fs::write(&empty, "").unwrap();
    for args in [
        format!(r#""{MARKER}""#),
        format!(r#"[{{"token":"{MARKER}"}}]"#),
        format!(r#"["{MARKER}",false]"#),
        format!(r#"{{"token":"{MARKER}""#),
    ] {
        let result = Config::load_with(Some(empty.clone()), Path::new("unused"), |key| {
            Ok(match key {
                "MCP_LENS_DOWNSTREAM_COMMAND" => Some("python3".into()),
                "MCP_LENS_DOWNSTREAM_ARGS" => Some(args.clone()),
                _ => None,
            })
        });
        let error = result.unwrap_err().to_string();
        assert!(error.contains("MCP_LENS_DOWNSTREAM_ARGS"), "{error}");
        assert!(
            !error.contains(MARKER),
            "configuration error exposed argument value"
        );
    }
    let result = Config::load_with(Some(empty.clone()), Path::new("unused"), |key| {
        Ok(match key {
            "MCP_LENS_DOWNSTREAM_COMMAND" => Some("python3".into()),
            "MCP_LENS_DOWNSTREAM_ARGS" => Some(format!(r#"["{MARKER}","argument with spaces"]"#)),
            _ => None,
        })
    })
    .unwrap();
    assert_eq!(
        result.active_server().unwrap().args.as_deref().unwrap(),
        [MARKER, "argument with spaces"]
    );
}

#[test]
fn allowed_origins_configuration_is_exact_and_backward_compatible() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("gateway.toml");
    std::fs::write(
        &path,
        "[listener]\nallowed_origins=['https://console.example','http://other.example:8001']",
    )
    .unwrap();
    let config = Config::load_with(Some(path.clone()), Path::new("unused"), |_| Ok(None)).unwrap();
    let http = config.http().unwrap();
    for origin in [
        "https://console.example",
        "HTTPS://CONSOLE.EXAMPLE:443",
        "http://other.example:8001",
        "http://localhost:8080",
        "http://127.0.0.1:8080",
    ] {
        assert!(http.allows_origin(origin), "{origin}");
    }
    for origin in [
        "https://console.example:444",
        "http://console.example",
        "http://other.example:8002",
        "http://localhost",
        "https://localhost:8080",
        "null",
    ] {
        assert!(!http.allows_origin(origin), "{origin}");
    }
    let config = Config::load_with(Some(path.clone()), Path::new("unused"), |key| {
        Ok((key == "MCP_LENS_ALLOWED_ORIGINS")
            .then(|| " https://another.example:8443 , http://frontend.example ".into()))
    })
    .unwrap();
    assert_eq!(
        config.listener.allowed_origins,
        ["https://another.example:8443", "http://frontend.example"]
    );
    let http = config.http().unwrap();
    assert!(http.allows_origin("http://frontend.example:80"));
    assert!(!http.allows_origin("http://frontend.example:8080"));
    assert!(http.allows_origin("https://another.example:8443"));
    assert!(!http.allows_origin("https://console.example"));
    let config = Config::load_with(Some(path), Path::new("unused"), |key| {
        Ok((key == "MCP_LENS_ALLOWED_ORIGINS").then(String::new))
    })
    .unwrap();
    assert!(config.listener.allowed_origins.is_empty());
    assert!(
        config
            .http()
            .unwrap()
            .allows_origin("http://localhost:8080")
    );
    for origin in [
        "",
        "null",
        "*",
        "https://*.example",
        "https://example.com:*",
        "https://example.com/",
        "https://example.com/path",
        "https://example.com?query",
        "https://example.com#frag",
        "https://synthetic-marker@example.com",
        "https://example.com:0",
        "https://example.com:65536",
        "file://example.com",
        "https://127.1",
    ] {
        let mut config = Config::default();
        config.listener.allowed_origins = vec![origin.into()];
        let error = config.http().unwrap_err().to_string();
        assert!(
            error.contains("listener.allowed_origins"),
            "{origin}: {error}"
        );
        assert!(!error.contains("synthetic-marker"));
    }
}

#[test]
fn non_loopback_warning_does_not_treat_acknowledgement_as_authentication() {
    let config = parse(EXAMPLE);
    assert!(config.listener_exposure_warning().is_none());
    let config = parse("[listener]\nhost='0.0.0.0'");
    let warning = config.listener_exposure_warning().unwrap();
    assert!(warning.contains("not acknowledged"));
    assert!(warning.contains("no built-in authentication"));
    assert!(warning.contains("Host and Origin checks are not authentication"));
    let config = parse("[listener]\nhost='0.0.0.0'\ntrusted_ingress_acknowledged=true");
    let warning = config.listener_exposure_warning().unwrap();
    assert!(warning.contains("acknowledged but not verified"));
    assert!(warning.contains("no built-in authentication"));
    assert!(config.http().is_ok());
    let config = Config::load_with(None, Path::new("unused"), |key| {
        Ok(match key {
            "MCP_LENS_HOST" => Some("0.0.0.0".into()),
            "MCP_LENS_TRUSTED_INGRESS_ACKNOWLEDGED" => Some("true".into()),
            _ => None,
        })
    })
    .unwrap();
    assert!(config.listener.trusted_ingress_acknowledged);
    assert!(
        Config::load_with(None, Path::new("unused"), |key| {
            Ok((key == "MCP_LENS_TRUSTED_INGRESS_ACKNOWLEDGED").then(|| "maybe".into()))
        })
        .is_err()
    );
}

#[tokio::test]
async fn registry_redaction_does_not_change_actual_downstream_configuration() {
    let config = parse(
        r#"
[[servers]]
name = "local"
transport = "stdio"
command = "fixture-program"
args = ["--token", "synthetic-argv"]
[[servers]]
name = "remote"
transport = "http"
url = "https://synthetic-user:synthetic-password@example.test/private-path?token=synthetic-query#synthetic-fragment"
"#,
    );
    let store = SqliteStore::open_with_max(":memory:", 1).await.unwrap();
    config.apply_registry(&store, 1).await.unwrap();
    match config.servers[0].downstream().unwrap() {
        super::Downstream::Stdio { program, args } => {
            assert_eq!(program, "fixture-program");
            assert_eq!(args, ["--token", "synthetic-argv"]);
        }
        _ => panic!("expected stdio"),
    }
    match config.servers[1].downstream().unwrap() {
        super::Downstream::Http { url } => {
            assert_eq!(url, config.servers[1].url.as_ref().unwrap().as_str());
        }
        _ => panic!("expected http"),
    }
    let rows: Vec<(Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT command,args_json,url FROM server_config ORDER BY name")
            .fetch_all(store.pool())
            .await
            .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                Some("[redacted]".into()),
                Some(r#"["[redacted]","[redacted]"]"#.into()),
                None
            ),
            (None, None, Some("https://example.test".into())),
        ]
    );
}

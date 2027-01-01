mod config;
mod operational;
mod otlp_metrics;
mod persistence;
mod routing;
use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use mcp_lens_core::operations::Operations;
use mcp_lens_core::protocol::Downstream;
use mcp_lens_core::{RequestSpan, SpanStore, cost::CostAttributor, protocol::BrokerConfig};
use mcp_lens_storage_sqlite::SqliteStore;
use opentelemetry::trace::TracerProvider;
use opentelemetry_otlp::{Protocol, WithExportConfig};
use opentelemetry_sdk::trace::SdkTracerProvider;
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    sync::Arc,
    time::Duration,
};

#[derive(Clone, Debug)]
struct HttpConfig {
    path: String,
    port: u16,
    bind_ip: Ipv4Addr,
    allowed_hosts: Vec<String>,
    allowed_origins: Vec<String>,
}

impl HttpConfig {
    fn new(path: String, port: u16) -> Result<Self, &'static str> {
        if port == 0 {
            return Err("MCP_LENS_PORT must be positive");
        }
        if matches!(
            path.as_str(),
            "/" | "/health" | "/healthz" | "/readyz" | "/metrics" | "/calls" | "/servers" | "/cost"
        ) || path.starts_with("/calls/")
            || !path.starts_with('/')
            || !path[1..].split('/').all(|segment| {
                !segment.is_empty()
                    && segment != "."
                    && segment != ".."
                    && segment.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
                    })
            })
        {
            return Err(
                "MCP_LENS_PATH must be an absolute static route distinct from dashboard and operational endpoints",
            );
        }
        Ok(Self {
            path,
            port,
            bind_ip: Ipv4Addr::LOCALHOST,
            allowed_hosts: Vec::new(),
            allowed_origins: vec![
                format!("http://127.0.0.1:{port}"),
                format!("http://localhost:{port}"),
            ],
        })
    }

    fn bind_address(&self) -> SocketAddrV4 {
        SocketAddrV4::new(self.bind_ip, self.port)
    }

    fn valid_authority(host: &str) -> bool {
        !host.contains(['@', '*'])
            && host
                .parse::<axum::http::uri::Authority>()
                .is_ok_and(|authority| {
                    !authority.host().is_empty()
                        && (authority.as_str() == authority.host()
                            || authority.port_u16().is_some())
                })
    }

    fn normalized_origin(origin: &str) -> Option<String> {
        let (scheme, authority) = origin.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "http" | "https")
            || !authority.is_ascii()
            || authority.contains(['/', '?', '#', '\\', '%'])
            || !Self::valid_authority(authority)
        {
            return None;
        }
        let authority = authority.parse::<axum::http::uri::Authority>().ok()?;
        let url = reqwest::Url::parse(origin).ok()?;
        let host = url.host_str()?;
        if !authority.host().eq_ignore_ascii_case(host) {
            return None;
        }
        let port = url.port_or_known_default().filter(|port| *port != 0)?;
        Some(format!("{scheme}://{}:{port}", host.to_ascii_lowercase()))
    }

    fn allows_origin(&self, origin: &str) -> bool {
        Self::normalized_origin(origin).is_some_and(|origin| self.allowed_origins.contains(&origin))
    }

    fn allows_host(&self, host: &str) -> bool {
        host == format!("127.0.0.1:{}", self.port)
            || host.eq_ignore_ascii_case(&format!("localhost:{}", self.port))
            || (self.port == 80 && (host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost")))
            || (Self::valid_authority(host)
                && host
                    .parse::<axum::http::uri::Authority>()
                    .is_ok_and(|authority| {
                        self.allowed_hosts.iter().any(|allowed| {
                            authority.as_str().eq_ignore_ascii_case(allowed)
                                || authority.host().eq_ignore_ascii_case(allowed)
                        })
                    }))
    }
}

#[cfg(test)]
#[derive(Clone)]
struct GatewayState {
    store: Arc<SqliteStore>,
    rate_microusd: Option<i64>,
    broker: BrokerConfig,
    http: HttpConfig,
}

async fn local_host(State(config): State<HttpConfig>, request: Request, next: Next) -> Response {
    use axum::response::IntoResponse;
    let allowed = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|host| config.allows_host(host));
    let mut origins = request.headers().get_all(header::ORIGIN).iter();
    let origin_allowed = match origins.next() {
        None => true,
        Some(origin) => {
            origins.next().is_none()
                && origin
                    .to_str()
                    .ok()
                    .is_some_and(|origin| config.allows_origin(origin))
        }
    };
    if allowed && origin_allowed {
        next.run(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

async fn dashboard_deadline(request: Request, next: Next) -> Response {
    use axum::response::IntoResponse;
    match tokio::time::timeout(Duration::from_secs(10), next.run(request)).await {
        Ok(response) => response,
        Err(_) => {
            tracing::warn!("dashboard request timed out");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CACHE_CONTROL, "no-store")],
                "Dashboard data temporarily unavailable",
            )
                .into_response()
        }
    }
}

#[cfg(test)]
fn build_app(state: GatewayState) -> Router {
    build_app_with_cost(state, CostAttributor::transient("downstream"))
}

#[cfg(test)]
fn build_app_with_cost(state: GatewayState, cost: CostAttributor) -> Router {
    build_operational_app(state, cost, Operations::default())
}

#[cfg(test)]
fn build_operational_app(
    state: GatewayState,
    cost: CostAttributor,
    operations: Operations,
) -> Router {
    let loaded = operational::registry_loaded(&state.broker.downstream);
    let route = routing::ServerRoute::known(
        cost.server_name().to_owned(),
        state.broker,
        cost,
        operations.clone(),
        &state.http,
        loaded,
    );
    let registry = routing::Registry::new(vec![route], state.store.clone(), state.rate_microusd);
    build_multi_app(state.http, state.store, registry, operations, loaded)
}

fn build_multi_app(
    http: HttpConfig,
    store: Arc<SqliteStore>,
    registry: routing::Registry,
    operations: Operations,
    registry_loaded: bool,
) -> Router {
    let readiness = operational::Readiness {
        operations,
        store: store.clone(),
        initialized: true,
        registry_loaded,
        servers: registry.health(),
    };
    let mcp = registry.router(&http.path);
    let ui = mcp_lens_ui::router(mcp_lens_ui::UiState { store })
        .layer(middleware::from_fn(dashboard_deadline));
    Router::new()
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .merge(mcp)
        .merge(ui)
        .merge(operational::router(readiness))
        .layer(middleware::from_fn_with_state(http, local_host))
}

type Cli = (Option<std::path::PathBuf>, Option<String>, Vec<String>);
fn parse_cli(
    args: impl IntoIterator<Item = String>,
) -> Result<Cli, Box<dyn std::error::Error + Send + Sync>> {
    let mut args = args.into_iter();
    let mut config = None;
    let mut command = None;
    let mut rest = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" if config.is_none() => {
                config = Some(args.next().ok_or("missing --config path")?.into())
            }
            "--config" => return Err("duplicate --config".into()),
            "--help" | "-h" => return Ok((config, Some("help".into()), Vec::new())),
            "--version" | "-V" => return Ok((config, Some("version".into()), Vec::new())),
            "healthcheck" | "seed-pricing" if command.is_none() => command = Some(arg),
            _ if command.as_deref() == Some("seed-pricing") => {
                rest.push(arg);
                rest.push(args.next().ok_or("missing seed-pricing option value")?);
            }
            _ => return Err(format!("unknown argument: {arg}").into()),
        }
    }
    Ok((config, command, rest))
}

#[tokio::main]
async fn main() -> Result<std::process::ExitCode, Box<dyn std::error::Error + Send + Sync>> {
    let args = std::env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|_| "CLI arguments must be valid UTF-8")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (path, command, args) = parse_cli(args)?;
    if command.as_deref() == Some("help") {
        println!(
            "mcp-lens-gateway [--version] [--config <path>] [healthcheck | seed-pricing --server <name> --tool <tool-or-wildcard> --model '<json>']\nseed-pricing is deprecated; prefer [[pricing]] in mcp-lens.toml."
        );
        return Ok(std::process::ExitCode::SUCCESS);
    }
    if command.as_deref() == Some("version") {
        println!("mcp-lens-gateway {}", env!("CARGO_PKG_VERSION"));
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let config = config::Config::load(path)?;
    let http = config.http()?;
    match command.as_deref() {
        Some("healthcheck") => {
            operational::healthcheck(&http).await?;
            return Ok(std::process::ExitCode::SUCCESS);
        }
        Some("seed-pricing") => {
            config.validate_storage()?;
            operational::init_logging(&config.observability.log_format)?;
            tracing::warn!("seed-pricing is deprecated; prefer [[pricing]] in mcp-lens.toml");
            persistence::seed_pricing(&config.storage, args).await?;
            return Ok(std::process::ExitCode::SUCCESS);
        }
        None => {}
        Some(_) => return Err("unknown command".into()),
    }
    let servers = config.runtime_servers()?;
    config.validate_storage()?;
    config.validate_new_database_pricing()?;
    operational::init_logging(&config.observability.log_format)?;
    if let Some(warning) = config.listener_exposure_warning() {
        tracing::warn!("{warning}");
    }
    let grace = Duration::from_millis(config.shutdown.grace_ms);
    let retention = persistence::RetentionConfig::new(&config.storage);
    let mut exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary);
    if let Some(endpoint) = &config.observability.otlp_endpoint {
        exporter = exporter.with_endpoint(endpoint);
    }
    let exporter = exporter.build()?;
    let store = persistence::open_store(&config.storage).await?;
    let startup = tokio::time::timeout(Duration::from_secs(30), async {
        config.apply_registry(&store, config::now()?).await?;
        persistence::cost_attributors(
            &store,
            servers
                .iter()
                .filter(|server| server.enabled)
                .map(|server| server.name.clone()),
        )
        .await
    })
    .await;
    let costs = match startup {
        Ok(Ok(costs)) => costs,
        Ok(Err(error)) => {
            persistence::close_store(&store).await?;
            return Err(error);
        }
        Err(_) => {
            persistence::close_store(&store).await?;
            return Err("SQLite registry or pricing startup timed out".into());
        }
    };
    let listener = match tokio::net::TcpListener::bind(http.bind_address()).await {
        Ok(listener) => listener,
        Err(error) => {
            persistence::close_store(&store).await?;
            return Err(error.into());
        }
    };
    let operations = Operations::with_payload_limit(
        config.limits.max_inflight,
        config.limits.max_inflight_per_server,
        config.limits.max_payload_bytes,
    );
    let provider = SdkTracerProvider::builder()
        .with_resource(
            opentelemetry_sdk::Resource::builder()
                .with_service_name(config.observability.service_name.clone())
                .build(),
        )
        .with_sampler(if config.observability.sampling_ratio == 1.0 {
            opentelemetry_sdk::trace::Sampler::AlwaysOn
        } else {
            opentelemetry_sdk::trace::Sampler::TraceIdRatioBased(
                config.observability.sampling_ratio,
            )
        })
        .with_batch_exporter(otlp_metrics::CountingExporter::new(
            exporter,
            operations.clone(),
        ))
        .with_batch_exporter(mcp_lens_storage_sqlite::SqliteSpanExporter::new(&store))
        .build();
    let mut routes = Vec::with_capacity(servers.len());
    let mut enabled_costs = costs.iter();
    for server in servers {
        if server.enabled {
            let cost = enabled_costs
                .next()
                .ok_or("missing server cost attributor")?
                .clone();
            routes.push(routing::ServerRoute::enabled(
                server.name.clone(),
                BrokerConfig {
                    downstream: server.downstream()?,
                    timeout: Duration::from_millis(config.timeout.downstream_ms),
                    tracer: provider.tracer("mcp-lens"),
                },
                cost,
                operations.clone(),
                &http,
            ));
        } else {
            routes.push(routing::ServerRoute::disabled(server.name));
        }
    }
    let registry = routing::Registry::new(
        routes,
        store.clone(),
        config.observability.http_rate_microusd,
    );
    registry.probe_all().await;
    config.log();
    let app = build_multi_app(
        http.clone(),
        store.clone(),
        registry.clone(),
        operations.clone(),
        !registry.enabled_names().is_empty(),
    );
    tracing::info!(address = %listener.local_addr()?, path = %http.path, enabled_servers = ?registry.enabled_names(), bare_endpoint_enabled = registry.enabled_names().len() == 1, "gateway listening (per-server paths under base path)");
    let retention = retention.spawn(store.clone());
    let forced = operational::serve(
        listener,
        app,
        operations,
        grace,
        Duration::from_millis(config.timeout.http_header_ms),
        || registry.close_sessions(),
    )
    .await;
    let retention_stopped = if let Some((stop, mut task)) = retention {
        stop.send_replace(true);
        match tokio::time::timeout(Duration::from_secs(5), &mut task).await {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                tracing::error!(%error, "retention worker failed during shutdown");
                false
            }
            Err(_) => {
                task.abort();
                tracing::warn!("retention worker shutdown timed out");
                false
            }
        }
    } else {
        true
    };
    let costs_drained = tokio::time::timeout(
        Duration::from_secs(35),
        futures::future::join_all(costs.iter().map(CostAttributor::drain)),
    )
    .await
    .is_ok();
    if !costs_drained {
        tracing::warn!("pending cost observations did not drain before shutdown deadline");
    }
    let shutdown = tokio::task::spawn_blocking(move || provider.shutdown()).await;
    persistence::close_store(&store).await?;
    shutdown??;
    let forced = forced? || !retention_stopped || !costs_drained;
    Ok(if forced {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cost_tests;

#[cfg(test)]
mod operational_tests;

#[cfg(test)]
mod persistence_tests;

#[cfg(test)]
mod ui_tests;

#[cfg(test)]
mod config_tests;

#[cfg(test)]
mod routing_tests;

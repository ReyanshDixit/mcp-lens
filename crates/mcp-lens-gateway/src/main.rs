mod config;
mod operational;
mod persistence;
use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use mcp_lens_core::operations::Operations;
use mcp_lens_core::{
    RequestSpan, SpanStore,
    cost::CostAttributor,
    protocol::{BrokerConfig, Downstream},
};
use mcp_lens_storage_sqlite::SqliteStore;
use opentelemetry::trace::TracerProvider;
use opentelemetry_otlp::{Protocol, WithExportConfig};
use opentelemetry_sdk::trace::SdkTracerProvider;
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
struct HttpConfig {
    path: String,
    port: u16,
    bind_ip: Ipv4Addr,
    allowed_hosts: Vec<String>,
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
    if allowed {
        next.run(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

async fn observe(State(state): State<GatewayState>, request: Request, next: Next) -> Response {
    let method = request.method().to_string();
    let started = Instant::now();
    let response = next.run(request).await;
    let cost = state.rate_microusd;
    let span = RequestSpan::finished(method, response.status().as_u16(), started.elapsed(), cost);
    if let Err(error) = state.store.record(&span).await {
        tracing::error!(%error, "failed to persist request span");
    }
    response
}

#[cfg(test)]
fn build_app(state: GatewayState) -> Router {
    build_app_with_cost(state, CostAttributor::transient("downstream"))
}

#[cfg(test)]
fn build_app_with_cost(state: GatewayState, cost: CostAttributor) -> Router {
    build_operational_app(state, cost, Operations::default())
}

fn build_operational_app(
    state: GatewayState,
    cost: CostAttributor,
    operations: Operations,
) -> Router {
    let readiness = operational::Readiness {
        operations: operations.clone(),
        store: state.store.clone(),
        initialized: true,
        registry_loaded: operational::registry_loaded(&state.broker.downstream),
    };
    let mut service = mcp_lens_core::protocol::streamable_http_with_operations(
        state.broker.clone(),
        cost,
        operations,
    );
    service
        .config
        .allowed_hosts
        .extend(state.http.allowed_hosts.iter().cloned());
    let http = state.http.clone();
    let mcp = Router::new()
        .route_service(&http.path, service)
        .route_layer(middleware::from_fn_with_state(state.clone(), observe));
    let ui = mcp_lens_ui::router(mcp_lens_ui::UiState {
        store: state.store.clone(),
    });
    Router::new()
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .with_state(state)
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
    let (path, command, args) = parse_cli(std::env::args().skip(1))?;
    if command.as_deref() == Some("help") {
        println!(
            "mcp-lens-gateway [--config <path>] [healthcheck | seed-pricing --server <name> --tool <tool-or-wildcard> --model '<json>']\nseed-pricing is deprecated; prefer [[pricing]] in mcp-lens.toml."
        );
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
    let server = config.active_server()?;
    let downstream = server.downstream()?;
    let server_name = server.name.clone();
    config.validate_storage()?;
    config.validate_new_database_pricing()?;
    operational::init_logging(&config.observability.log_format)?;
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
    config.apply_registry(&store, config::now()?).await?;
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
        .with_batch_exporter(exporter)
        .with_batch_exporter(mcp_lens_storage_sqlite::SqliteSpanExporter::new(&store))
        .build();
    let state = GatewayState {
        http: http.clone(),
        store: store.clone(),
        rate_microusd: config.observability.http_rate_microusd,
        broker: BrokerConfig {
            downstream,
            timeout: Duration::from_millis(config.timeout.downstream_ms),
            tracer: provider.tracer("mcp-lens"),
        },
    };
    let cost = persistence::cost_attributor(&store, server_name).await?;
    config.log();
    let operations = Operations::default();
    let app = build_operational_app(state, cost.clone(), operations.clone());
    let listener = tokio::net::TcpListener::bind(http.bind_address()).await?;
    tracing::info!(address = %listener.local_addr()?, path = %http.path, "gateway listening");
    let retention = retention.spawn(store.clone());
    let forced = operational::serve(listener, app, operations, grace).await;
    if let Some((stop, task)) = retention {
        stop.send_replace(true);
        task.await?;
    }
    cost.drain().await;
    let shutdown = tokio::task::spawn_blocking(move || provider.shutdown()).await;
    store.close().await;
    shutdown??;
    let forced = forced?;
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

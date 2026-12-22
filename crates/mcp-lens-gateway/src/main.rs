mod operational;
mod persistence;
use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{Html, Response},
    routing::get,
};
use mcp_lens_core::operations::Operations;
use mcp_lens_core::{
    RequestSpan, SpanStore, compute_cost_microusd,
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
}

impl HttpConfig {
    fn new(path: String, port: u16) -> Result<Self, &'static str> {
        if port == 0 {
            return Err("MCP_LENS_PORT must be positive");
        }
        if matches!(
            path.as_str(),
            "/health" | "/healthz" | "/readyz" | "/metrics"
        ) || !path.starts_with('/')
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
                "MCP_LENS_PATH must be an absolute static route distinct from operational endpoints",
            );
        }
        Ok(Self {
            path,
            port,
            bind_ip: Ipv4Addr::LOCALHOST,
        })
    }

    fn from_env() -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let path = match std::env::var("MCP_LENS_PATH") {
            Ok(value) => value,
            Err(std::env::VarError::NotPresent) => "/mcp".into(),
            Err(error) => return Err(error.into()),
        };
        let port = match std::env::var("MCP_LENS_PORT") {
            Ok(value) => value.parse()?,
            Err(std::env::VarError::NotPresent) => 8080,
            Err(error) => return Err(error.into()),
        };
        let mut config = Self::new(path, port)?;
        config.bind_ip = match std::env::var("MCP_LENS_BIND_ADDR") {
            Ok(value) => match value.parse::<Ipv4Addr>()? {
                address @ (Ipv4Addr::LOCALHOST | Ipv4Addr::UNSPECIFIED) => address,
                _ => return Err("MCP_LENS_BIND_ADDR must be 127.0.0.1 or 0.0.0.0".into()),
            },
            Err(std::env::VarError::NotPresent) => Ipv4Addr::LOCALHOST,
            Err(error) => return Err(error.into()),
        };
        Ok(config)
    }

    fn bind_address(&self) -> SocketAddrV4 {
        SocketAddrV4::new(self.bind_ip, self.port)
    }

    fn allows_host(&self, host: &str) -> bool {
        host == format!("127.0.0.1:{}", self.port)
            || host.eq_ignore_ascii_case(&format!("localhost:{}", self.port))
            || (self.port == 80 && (host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost")))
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

async fn dashboard(State(state): State<GatewayState>) -> Result<Html<String>, StatusCode> {
    let summary = state.store.summary().await.map_err(|error| {
        tracing::error!(%error, "failed to read request summary");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(Html(mcp_lens_ui::dashboard(&summary).into_string()))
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
    let service = mcp_lens_core::protocol::streamable_http_with_operations(
        state.broker.clone(),
        cost,
        operations,
    );
    let http = state.http.clone();
    let mcp = Router::new()
        .route_service(&http.path, service)
        .route_layer(middleware::from_fn_with_state(state.clone(), observe));
    Router::new()
        .route("/", get(dashboard))
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .with_state(state)
        .merge(mcp)
        .merge(operational::router(readiness))
        .layer(middleware::from_fn_with_state(http, local_host))
}

#[tokio::main]
async fn main() -> Result<std::process::ExitCode, Box<dyn std::error::Error + Send + Sync>> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("healthcheck") => {
            operational::healthcheck(&HttpConfig::from_env()?).await?;
            return Ok(std::process::ExitCode::SUCCESS);
        }
        Some("seed-pricing") => {
            operational::init_logging()?;
            persistence::seed_pricing(args).await?;
            return Ok(std::process::ExitCode::SUCCESS);
        }
        Some(_) => return Err("unknown command".into()),
        None => {}
    }
    let http = HttpConfig::from_env()?;
    operational::init_logging()?;
    let grace = operational::shutdown_grace()?;
    let retention = persistence::RetentionConfig::from_env()?;
    let rate_microusd = match std::env::var("MCP_LENS_HTTP_RATE_MICROUSD") {
        Ok(value) => Some(compute_cost_microusd(1, value.parse()?).ok_or("rate exceeds i64")?),
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };
    let downstream = match (
        std::env::var("MCP_LENS_DOWNSTREAM_HTTP").ok(),
        std::env::var("MCP_LENS_DOWNSTREAM_COMMAND").ok(),
    ) {
        (Some(url), None) => Downstream::Http { url },
        (None, Some(program)) => Downstream::Stdio {
            program,
            args: serde_json::from_str(
                &std::env::var("MCP_LENS_DOWNSTREAM_ARGS").unwrap_or_else(|_| "[]".to_owned()),
            )?,
        },
        _ => {
            return Err(
                "Set exactly one of MCP_LENS_DOWNSTREAM_HTTP or MCP_LENS_DOWNSTREAM_COMMAND".into(),
            );
        }
    };
    let timeout_ms: u64 = std::env::var("MCP_LENS_TIMEOUT_MS")
        .unwrap_or_else(|_| "30000".to_owned())
        .parse()?;
    if timeout_ms == 0 {
        return Err("MCP_LENS_TIMEOUT_MS must be positive".into());
    }
    let store = persistence::open_store().await?;
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .build()?;
    let provider = SdkTracerProvider::builder()
        .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
        .with_batch_exporter(exporter)
        .with_batch_exporter(mcp_lens_storage_sqlite::SqliteSpanExporter::new(&store))
        .build();
    let state = GatewayState {
        http: http.clone(),
        store: store.clone(),
        rate_microusd,
        broker: BrokerConfig {
            downstream,
            timeout: Duration::from_millis(timeout_ms),
            tracer: provider.tracer("mcp-lens"),
        },
    };
    let server_name = match std::env::var("MCP_LENS_SERVER_NAME") {
        Ok(name) if !name.trim().is_empty() => name,
        Ok(_) => return Err("MCP_LENS_SERVER_NAME must not be empty".into()),
        Err(std::env::VarError::NotPresent) => "downstream".into(),
        Err(error) => return Err(error.into()),
    };
    persistence::register_server(&store, &server_name, &state.broker.downstream).await?;
    let cost = persistence::cost_attributor(&store, server_name).await?;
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

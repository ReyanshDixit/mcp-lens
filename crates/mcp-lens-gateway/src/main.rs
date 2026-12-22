use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{Html, Response},
    routing::get,
};
use mcp_lens_core::{
    RequestSpan, SpanStore, compute_cost_microusd,
    protocol::{BrokerConfig, Downstream},
};
use mcp_lens_storage_sqlite::SqliteStore;
use opentelemetry::trace::TracerProvider;
use opentelemetry_otlp::{Protocol, WithExportConfig};
use opentelemetry_sdk::trace::SdkTracerProvider;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct GatewayState {
    store: Arc<SqliteStore>,
    rate_microusd: Option<i64>,
    broker: BrokerConfig,
}

async fn local_host(request: Request, next: Next) -> Response {
    use axum::response::IntoResponse;
    let allowed = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|host| matches!(host, "127.0.0.1:8080" | "localhost:8080"));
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

fn build_app(state: GatewayState) -> Router {
    let service = mcp_lens_core::protocol::streamable_http(state.broker.clone());
    let mcp = Router::new()
        .route_service("/mcp", service)
        .route_layer(middleware::from_fn_with_state(state.clone(), observe));
    Router::new()
        .route("/", get(dashboard))
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .with_state(state)
        .merge(mcp)
        .layer(middleware::from_fn(local_host))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt::init();
    let path = std::env::var_os("MCP_LENS_DATABASE").unwrap_or_else(|| "mcp-lens.sqlite".into());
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
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .build()?;
    let provider = SdkTracerProvider::builder()
        .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
        .with_batch_exporter(exporter)
        .build();
    let state = GatewayState {
        store: Arc::new(SqliteStore::open(path).await?),
        rate_microusd,
        broker: BrokerConfig {
            downstream,
            timeout: Duration::from_millis(timeout_ms),
            tracer: provider.tracer("mcp-lens"),
        },
    };
    let app = build_app(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080").await?;
    tracing::info!("listening on http://127.0.0.1:8080");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "failed to subscribe to shutdown");
            }
        })
        .await?;
    tokio::task::spawn_blocking(move || provider.shutdown()).await??;
    Ok(())
}

#[cfg(test)]
mod tests;

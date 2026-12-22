use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{Html, Response},
    routing::get,
};
use mcp_lens_core::{RequestSpan, SpanStore, compute_cost_microusd};
use mcp_lens_storage_sqlite::SqliteStore;
use std::{sync::Arc, time::Instant};

#[derive(Clone)]
struct GatewayState {
    store: Arc<SqliteStore>,
    rate_microusd: Option<i64>,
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt::init();
    let path = std::env::var_os("MCP_LENS_DATABASE").unwrap_or_else(|| "mcp-lens.sqlite".into());
    let rate_microusd = match std::env::var("MCP_LENS_HTTP_RATE_MICROUSD") {
        Ok(value) => Some(compute_cost_microusd(1, value.parse()?).ok_or("rate exceeds i64")?),
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };
    let state = GatewayState {
        store: Arc::new(SqliteStore::open(path).await?),
        rate_microusd,
    };
    let service = mcp_lens_core::protocol::streamable_http();
    let mcp = Router::new()
        .route_service("/mcp", service)
        .route_layer(middleware::from_fn_with_state(state.clone(), observe));
    let app = Router::new()
        .route("/", get(dashboard))
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .with_state(state)
        .merge(mcp)
        .layer(middleware::from_fn(local_host));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080").await?;
    tracing::info!("listening on http://127.0.0.1:8080");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "failed to subscribe to shutdown");
            }
        })
        .await?;
    Ok(())
}

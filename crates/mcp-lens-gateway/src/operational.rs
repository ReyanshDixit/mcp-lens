use super::{Downstream, HttpConfig, SpanStore, SqliteStore};
use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::get};
use mcp_lens_core::operations::Operations;
use serde_json::json;
use std::{sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    sync::oneshot,
    time::{Instant, timeout, timeout_at},
};

#[derive(Clone)]
pub(crate) struct Readiness {
    pub operations: Operations,
    pub store: Arc<SqliteStore>,
    pub initialized: bool,
    pub registry_loaded: bool,
}

pub(crate) fn registry_loaded(downstream: &Downstream) -> bool {
    match downstream {
        Downstream::Stdio { program, .. } => !program.trim().is_empty(),
        Downstream::Http { url } => reqwest::Url::parse(url)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some()),
    }
}

async fn ready(State(state): State<Readiness>) -> impl IntoResponse {
    let mut failed = Vec::new();
    if !state.initialized || !state.operations.accepting() {
        failed.push("gateway_initialized");
    }
    if !state.registry_loaded {
        failed.push("downstream_registry_loaded");
    }
    if !matches!(
        timeout(Duration::from_millis(250), state.store.summary()).await,
        Ok(Ok(_))
    ) {
        failed.push("storage_reachable");
    }
    if failed.is_empty() {
        (
            StatusCode::OK,
            Json(json!({"status":"ready","failed_checks":[]})),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status":"not_ready","failed_checks":failed})),
        )
    }
}

async fn metrics(State(state): State<Readiness>) -> impl IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        state.operations.prometheus(),
    )
}

pub(crate) fn router(state: Readiness) -> Router {
    Router::new()
        .route("/healthz", get(|| async { StatusCode::OK }))
        .route("/readyz", get(ready))
        .route("/metrics", get(metrics))
        .with_state(state)
}

pub(crate) fn init_logging() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match std::env::var("MCP_LENS_LOG_FORMAT") {
        Ok(format) if format == "json" => tracing_subscriber::fmt()
            .json()
            .with_current_span(true)
            .with_span_list(true)
            .try_init()?,
        Ok(format) if format == "text" => tracing_subscriber::fmt().try_init()?,
        Err(std::env::VarError::NotPresent) => tracing_subscriber::fmt().try_init()?,
        Ok(_) => return Err("MCP_LENS_LOG_FORMAT must be text or json".into()),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub(crate) fn shutdown_grace() -> Result<Duration, Box<dyn std::error::Error + Send + Sync>> {
    let milliseconds = match std::env::var("MCP_LENS_SHUTDOWN_GRACE_MS") {
        Ok(value) => value.parse::<u64>()?,
        Err(std::env::VarError::NotPresent) => 30_000,
        Err(error) => return Err(error.into()),
    };
    let grace = Duration::from_millis(milliseconds);
    Instant::now()
        .checked_add(grace)
        .ok_or("shutdown grace exceeds timer range")?;
    Ok(grace)
}

#[cfg(unix)]
async fn termination() -> std::io::Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        _ = terminate.recv() => Ok(()),
    }
}

#[cfg(not(unix))]
async fn termination() -> std::io::Result<()> {
    tokio::signal::ctrl_c().await
}

pub(crate) async fn wait_for_grace(operations: &Operations, grace: Duration) -> usize {
    operations.stop_accepting();
    if timeout(grace, operations.wait_idle()).await.is_ok() {
        0
    } else {
        operations.force_cancel()
    }
}

pub(crate) async fn serve(
    listener: TcpListener,
    app: Router,
    operations: Operations,
    grace: Duration,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let (stop, stopped) = oneshot::channel();
    let mut server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stopped.await;
            })
            .await
    });
    tokio::select! {
        result = &mut server => {
            result??;
            return Ok(false);
        }
        signal = termination() => signal?,
    }
    operations.stop_accepting();
    let _ = stop.send(());
    let deadline = Instant::now()
        .checked_add(grace)
        .ok_or("shutdown grace exceeds timer range")?;
    let cancelled = wait_for_grace(&operations, grace).await;
    if cancelled > 0 {
        tracing::warn!(
            cancelled,
            "shutdown grace elapsed; cancelling in-flight tool calls"
        );
        let _ = timeout(Duration::from_millis(250), operations.wait_idle()).await;
    }
    let server_deadline = if cancelled > 0 {
        Instant::now() + Duration::from_millis(100)
    } else {
        deadline
    };
    match timeout_at(server_deadline, &mut server).await {
        Ok(result) => result??,
        Err(_) => server.abort(),
    }
    Ok(operations.cancelled_count() > 0 || (cancelled > 0 && operations.inflight() > 0))
}

pub(crate) async fn healthcheck(
    config: &HttpConfig,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()?;
    let response = client
        .get(format!("http://127.0.0.1:{}/healthz", config.port))
        .send()
        .await?;
    if response.status() != StatusCode::OK {
        return Err("healthz returned a non-200 status".into());
    }
    Ok(())
}

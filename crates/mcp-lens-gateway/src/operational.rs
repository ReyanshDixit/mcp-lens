#[cfg(test)]
use super::Downstream;
use super::{HttpConfig, SqliteStore, routing::ServerHealth};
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
    pub servers: Vec<ServerHealth>,
}

#[cfg(test)]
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
        timeout(
            Duration::from_millis(250),
            state.store.get_tenant("default")
        )
        .await,
        Ok(Ok(Some(_)))
    ) {
        failed.push("storage_reachable");
    }
    let ready = failed.is_empty();
    let mut failed = failed.into_iter().map(str::to_owned).collect::<Vec<_>>();
    if state.registry_loaded {
        failed.extend(
            state
                .servers
                .iter()
                .filter(|server| server.enabled && !server.available())
                .map(|server| format!("downstream:{}", server.name)),
        );
    }
    let servers = state
        .servers
        .iter()
        .map(|server| json!({"name":server.name,"enabled":server.enabled,"status":server.status()}))
        .collect::<Vec<_>>();
    (
        if ready {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(
            json!({"status":if ready { "ready" } else { "not_ready" },"failed_checks":failed,"servers":servers}),
        ),
    )
}

async fn metrics(State(state): State<Readiness>) -> impl IntoResponse {
    (
        [
            (
                axum::http::header::CONTENT_TYPE,
                "text/plain; version=0.0.4; charset=utf-8",
            ),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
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

pub(crate) fn init_logging(format: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if format == "json" {
        tracing_subscriber::fmt()
            .json()
            .with_current_span(true)
            .with_span_list(true)
            .try_init()?;
    } else {
        tracing_subscriber::fmt().try_init()?;
    }
    Ok(())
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
    close_sessions: impl FnOnce(),
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let (stop, stopped) = oneshot::channel();
    let mut server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stopped.await;
            })
            .await
    });
    let (early_exit, signal) = tokio::select! {
        result = &mut server => (Some(result), Ok(())),
        signal = termination() => (None, signal),
    };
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
    close_sessions();
    operations.close_connections();
    let cleanup_deadline = if cancelled > 0 {
        Instant::now() + Duration::from_millis(100)
    } else {
        deadline
    };
    let (server_result, closed) = tokio::join!(
        async {
            match early_exit {
                Some(result) => Ok(result),
                None => timeout_at(cleanup_deadline, &mut server).await,
            }
        },
        timeout_at(cleanup_deadline, operations.wait_connections_closed())
    );
    let server_timed_out = server_result.is_err();
    match server_result {
        Ok(result) => result??,
        Err(_) => {
            tracing::warn!("HTTP listener cleanup exceeded shared shutdown deadline");
            server.abort();
        }
    }
    if closed.is_err() {
        tracing::warn!("downstream connection cleanup exceeded shared shutdown deadline");
    }
    signal?;
    Ok(operations.cancelled_count() > 0
        || (cancelled > 0 && operations.inflight() > 0)
        || closed.is_err()
        || server_timed_out)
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

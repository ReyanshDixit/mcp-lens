use crate::{HttpConfig, RequestSpan, SpanStore, SqliteStore};
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
    routing::any,
};
use mcp_lens_core::{
    cost::CostAttributor,
    operations::{AdmissionRejection, Operations},
    protocol::{BrokerConfig, Downstream, LensServer, streamable_http_with_operations},
};
use rmcp::{
    RoleClient,
    model::{
        ClientCapabilities, ClientJsonRpcMessage, ClientNotification, ClientRequest,
        Implementation, InitializeRequest, InitializeRequestParams, InitializedNotification,
        ProtocolVersion, RequestId, ServerJsonRpcMessage, ServerResult,
    },
    transport::{
        StreamableHttpClientTransport, TokioChildProcess, Transport,
        streamable_http_client::StreamableHttpClientTransportConfig,
        streamable_http_server::{StreamableHttpService, session::local::LocalSessionManager},
    },
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{process::Command, sync::Mutex, time::timeout};
use tower::ServiceExt;

type McpService = StreamableHttpService<LensServer, LocalSessionManager>;

#[derive(Clone)]
pub(crate) struct ServerHealth {
    pub name: String,
    pub enabled: bool,
    available: Arc<AtomicBool>,
}

impl ServerHealth {
    fn new(name: String, enabled: bool, available: bool) -> Self {
        Self {
            name,
            enabled,
            available: Arc::new(AtomicBool::new(available)),
        }
    }

    pub fn available(&self) -> bool {
        self.available.load(Ordering::Acquire)
    }

    pub fn status(&self) -> &'static str {
        if !self.enabled {
            "disabled"
        } else if self.available() {
            "up"
        } else {
            "down"
        }
    }
}

pub(crate) struct ServerRoute {
    health: ServerHealth,
    service: Option<(McpService, Operations)>,
    probe: Option<(Downstream, Duration)>,
    probe_lock: Mutex<()>,
}

impl ServerRoute {
    pub fn disabled(name: String) -> Self {
        Self {
            health: ServerHealth::new(name, false, false),
            service: None,
            probe: None,
            probe_lock: Mutex::new(()),
        }
    }

    pub fn enabled(
        name: String,
        broker: BrokerConfig,
        cost: CostAttributor,
        operations: Operations,
        http: &HttpConfig,
    ) -> Self {
        let downstream = broker.downstream.clone();
        let bound = broker.timeout.min(Duration::from_secs(2));
        let mut service = streamable_http_with_operations(broker, cost, operations.clone());
        service
            .config
            .allowed_hosts
            .extend(http.allowed_hosts.iter().cloned());
        service
            .config
            .allowed_origins
            .clone_from(&http.allowed_origins);
        Self {
            health: ServerHealth::new(name, true, false),
            service: Some((service, operations)),
            probe: Some((downstream, bound)),
            probe_lock: Mutex::new(()),
        }
    }

    #[cfg(test)]
    pub fn known(
        name: String,
        broker: BrokerConfig,
        cost: CostAttributor,
        operations: Operations,
        http: &HttpConfig,
        available: bool,
    ) -> Self {
        let mut route = Self::enabled(name, broker, cost, operations, http);
        route.health.available.store(available, Ordering::Release);
        route.probe = None;
        route
    }

    pub async fn check(&self) {
        let Some((downstream, bound)) = &self.probe else {
            return;
        };
        let Ok(_guard) = self.probe_lock.try_lock() else {
            return;
        };
        if self.health.available() {
            return;
        }
        let available = probe_downstream(downstream, *bound).await.is_ok();
        self.health.available.store(available, Ordering::Release);
        if !available {
            tracing::warn!(server_name = %self.health.name, "downstream unavailable during initialization probe");
        }
    }

    async fn available(&self) -> bool {
        if self.health.available() {
            return true;
        }
        if self.probe.is_some() {
            self.check().await;
        }
        self.health.available()
    }
}

async fn probe_downstream(downstream: &Downstream, bound: Duration) -> Result<(), String> {
    match downstream {
        Downstream::Stdio { program, args } => {
            let mut command = Command::new(program);
            command.args(args);
            let transport = TokioChildProcess::new(command).map_err(|e| e.to_string())?;
            probe_transport(transport, bound).await
        }
        Downstream::Http { url } => {
            let client = reqwest::Client::builder()
                .connect_timeout(bound)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())?;
            let transport = StreamableHttpClientTransport::with_client(
                client,
                StreamableHttpClientTransportConfig::with_uri(url.clone())
                    .reinit_on_expired_session(false),
            );
            probe_transport(transport, bound).await
        }
    }
}

async fn probe_transport<T: Transport<RoleClient>>(
    mut transport: T,
    bound: Duration,
) -> Result<(), String> {
    let request = ClientRequest::InitializeRequest(InitializeRequest::new(
        InitializeRequestParams::new(
            ClientCapabilities::default(),
            Implementation::new("mcp-lens-probe", env!("CARGO_PKG_VERSION")),
        )
        .with_protocol_version(ProtocolVersion::V_2025_11_25),
    ));
    let result = timeout(bound, async {
        transport
            .send(ClientJsonRpcMessage::request(request, RequestId::Number(1)))
            .await
            .map_err(|e| e.to_string())?;
        loop {
            match transport.receive().await {
                Some(ServerJsonRpcMessage::Response(response))
                    if response.id == RequestId::Number(1) =>
                {
                    let ServerResult::InitializeResult(info) = response.result else {
                        return Err("invalid initialize response".to_owned());
                    };
                    if !info.protocol_version.has_initialize()
                        || !ProtocolVersion::KNOWN_VERSIONS.contains(&info.protocol_version)
                    {
                        return Err("unsupported initialize protocol".to_owned());
                    }
                    transport
                        .send(ClientJsonRpcMessage::notification(
                            ClientNotification::InitializedNotification(
                                InitializedNotification::default(),
                            ),
                        ))
                        .await
                        .map_err(|e| e.to_string())?;
                    return Ok(());
                }
                Some(ServerJsonRpcMessage::Error(error))
                    if error.id == Some(RequestId::Number(1)) =>
                {
                    return Err(error.error.message.to_string());
                }
                Some(_) => {}
                None => return Err("downstream ended before initialize".to_owned()),
            }
        }
    })
    .await;
    if !matches!(
        timeout(Duration::from_millis(100), transport.close()).await,
        Ok(Ok(()))
    ) {
        tracing::warn!("downstream probe transport did not close cleanly");
    }
    result.map_err(|_| "downstream initialization probe timed out".to_owned())?
}

#[derive(Clone)]
pub(crate) struct Registry {
    routes: Arc<BTreeMap<String, ServerRoute>>,
    store: Arc<SqliteStore>,
    rate_microusd: Option<i64>,
}

impl Registry {
    pub fn new(
        routes: Vec<ServerRoute>,
        store: Arc<SqliteStore>,
        rate_microusd: Option<i64>,
    ) -> Self {
        Self {
            routes: Arc::new(
                routes
                    .into_iter()
                    .map(|route| (route.health.name.clone(), route))
                    .collect(),
            ),
            store,
            rate_microusd,
        }
    }

    pub async fn probe_all(&self) {
        futures::future::join_all(
            self.routes
                .values()
                .filter(|r| r.health.enabled)
                .map(ServerRoute::check),
        )
        .await;
    }

    pub fn health(&self) -> Vec<ServerHealth> {
        self.routes
            .values()
            .map(|route| route.health.clone())
            .collect()
    }

    pub fn enabled_names(&self) -> Vec<&str> {
        self.routes
            .values()
            .filter(|r| r.health.enabled)
            .map(|r| r.health.name.as_str())
            .collect()
    }

    pub fn close_sessions(&self) {
        for route in self.routes.values() {
            if let Some((service, _)) = &route.service {
                service.config.cancellation_token.cancel();
            }
        }
    }

    pub fn router(&self, base: &str) -> Router {
        Router::new()
            .route(base, any(bare))
            .route(&format!("{base}/{{server}}"), any(per_server))
            .with_state(self.clone())
    }

    async fn dispatch(&self, name: &str, request: Request) -> Response {
        let Some(route) = self.routes.get(name) else {
            return (StatusCode::NOT_FOUND, Json(json!({"error":"unknown_server","message":"Unknown downstream server","server_name":name,"servers":self.routes.keys().collect::<Vec<_>>()}))).into_response();
        };
        let Some((service, operations)) = &route.service else {
            return (StatusCode::NOT_FOUND, Json(json!({"error":"disabled_server","message":"Downstream server is disabled","server_name":name}))).into_response();
        };
        if !route.available().await {
            return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"downstream_unavailable","message":"Downstream server is unavailable","server_name":name}))).into_response();
        }
        if request.method() == Method::POST
            && !request.headers().contains_key("mcp-session-id")
            && let Err(reason) = operations.check_admission(name)
        {
            let (error, message) = match reason {
                AdmissionRejection::ShuttingDown => ("shutting_down", "Gateway is shutting down"),
                AdmissionRejection::GlobalLimit | AdmissionRejection::PerServerLimit => {
                    ("admission_rejected", "Gateway at capacity")
                }
            };
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error":error,"message":message,"server_name":name})),
            )
                .into_response();
        }
        let method = request.method().to_string();
        let start = Instant::now();
        let response = match service.clone().oneshot(request).await {
            Ok(response) => response.into_response(),
            Err(error) => match error {},
        };
        let span = tracing::info_span!("mcp_route", server_name = %name).in_scope(|| {
            RequestSpan::finished(
                method,
                response.status().as_u16(),
                start.elapsed(),
                self.rate_microusd,
            )
        });
        match timeout(Duration::from_secs(5), self.store.record(&span)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::error!(server_name = %name, %error, "failed to persist request span")
            }
            Err(_) => tracing::warn!(server_name = %name, "request span persistence timed out"),
        }
        response
    }
}

async fn bare(State(registry): State<Registry>, request: Request) -> Response {
    let enabled = registry.enabled_names();
    match enabled.as_slice() {
        [name] => registry.dispatch(name, request).await,
        [] => (StatusCode::NOT_FOUND, Json(json!({"error":"not_configured","message":"No enabled downstream servers configured","servers":[]}))).into_response(),
        _ => (StatusCode::NOT_FOUND, Json(json!({"error":"multiple_servers","message":"Multiple enabled servers; use a per-server path","servers":enabled}))).into_response(),
    }
}

async fn per_server(
    State(registry): State<Registry>,
    Path(server): Path<String>,
    request: Request,
) -> Response {
    registry.dispatch(&server, request).await
}

#[cfg(test)]
mod probe_tests {
    use super::*;
    use std::{
        future::{Future, pending, ready},
        sync::atomic::AtomicUsize,
    };

    struct HangingProbe {
        close_calls: Arc<AtomicUsize>,
        hang_on_close: bool,
    }

    impl Transport<RoleClient> for HangingProbe {
        type Error = std::io::Error;

        fn send(
            &mut self,
            _message: ClientJsonRpcMessage,
        ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
            ready(Ok(()))
        }

        fn receive(&mut self) -> impl Future<Output = Option<ServerJsonRpcMessage>> + Send {
            pending()
        }

        async fn close(&mut self) -> Result<(), Self::Error> {
            self.close_calls.fetch_add(1, Ordering::SeqCst);
            if self.hang_on_close {
                pending::<()>().await;
            }
            Ok(())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn initialization_timeout_still_closes_probe_transport() {
        let bound = Duration::from_millis(73);
        let close_calls = Arc::new(AtomicUsize::new(0));
        let start = tokio::time::Instant::now();
        let result = probe_transport(
            HangingProbe {
                close_calls: close_calls.clone(),
                hang_on_close: false,
            },
            bound,
        )
        .await;
        assert_eq!(
            result.unwrap_err(),
            "downstream initialization probe timed out"
        );
        assert_eq!(close_calls.load(Ordering::SeqCst), 1);
        assert_eq!(start.elapsed(), bound);
    }

    #[tokio::test(start_paused = true)]
    async fn initialization_timeout_has_bounded_close_cleanup() {
        let bound = Duration::from_millis(73);
        let close_calls = Arc::new(AtomicUsize::new(0));
        let start = tokio::time::Instant::now();
        let result = probe_transport(
            HangingProbe {
                close_calls: close_calls.clone(),
                hang_on_close: true,
            },
            bound,
        )
        .await;
        assert_eq!(
            result.unwrap_err(),
            "downstream initialization probe timed out"
        );
        assert_eq!(close_calls.load(Ordering::SeqCst), 1);
        assert_eq!(start.elapsed(), bound + Duration::from_millis(100));
    }
}

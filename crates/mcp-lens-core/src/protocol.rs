use crate::cost::CostAttributor;
use crate::operations::{AdmissionRejection, ConnectionGuard, Operations};
use crate::{http_transport::TraceHttpClient, trace_context::ToolSpan};
use futures::{StreamExt, future::BoxFuture, stream::FuturesUnordered};
use opentelemetry_sdk::trace::SdkTracer;
use rmcp::model::*;
use rmcp::{
    RoleClient, RoleServer, ServerHandler,
    model::{
        ClientJsonRpcMessage, ClientNotification, ClientRequest, ErrorCode, ErrorData, GetMeta,
        Implementation, ProtocolVersion, RequestId, ServerCapabilities, ServerConfig,
        ServerJsonRpcMessage, ServerResult,
    },
    service::{NotificationContext, Peer, RequestContext, ServiceError},
    transport::{
        StreamableHttpClientTransport, TokioChildProcess, Transport,
        streamable_http_client::StreamableHttpClientTransportConfig,
        streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    },
};
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};
use tokio::{
    process::Command,
    sync::{OnceCell, mpsc, oneshot},
    time::{interval, timeout},
};
use tracing::Instrument;

#[derive(Clone, Debug)]
pub enum Downstream {
    Stdio { program: String, args: Vec<String> },
    Http { url: String },
}

#[derive(Clone)]
pub struct BrokerConfig {
    pub downstream: Downstream,
    pub timeout: Duration,
    pub tracer: SdkTracer,
}

fn timeout_error() -> ErrorData {
    ErrorData::new(ErrorCode(-32001), "Downstream request timed out", None)
}

fn transport_error() -> ErrorData {
    ErrorData::new(ErrorCode(-32000), "Downstream transport unavailable", None)
}

fn service_error(error: ServiceError, server_name: &str) -> ErrorData {
    match error {
        ServiceError::McpError(error) => error,
        ServiceError::Timeout { .. } => timeout_error(),
        other => {
            tracing::warn!(%server_name, %other, "MCP transport failure");
            transport_error()
        }
    }
}

struct PayloadBudget {
    remaining: usize,
}

impl std::io::Write for PayloadBudget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .ok_or_else(|| std::io::Error::other("tool result exceeds payload budget"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn limit_tool_result(response: ServerResult, max_bytes: usize) -> Result<ServerResult, ErrorData> {
    let mut budget = PayloadBudget {
        remaining: max_bytes,
    };
    match serde_json::to_writer(&mut budget, &response) {
        Ok(()) => Ok(response),
        Err(error) if error.is_io() => Err(ErrorData::new(
            ErrorCode(-32005),
            "Downstream tool result exceeds maximum payload size",
            None,
        )),
        Err(_) => Err(ErrorData::internal_error("Invalid downstream result", None)),
    }
}

type Reply = Result<ServerResult, ErrorData>;
type SendReply = (Option<RequestId>, Result<(), ErrorData>);

enum BrokerCommand {
    Request(RequestId, RequestId, ClientRequest, oneshot::Sender<Reply>),
    Wire(ClientJsonRpcMessage),
}

struct DownstreamSession {
    sender: mpsc::Sender<BrokerCommand>,
    shutdown: Option<oneshot::Sender<()>>,
    next_id: AtomicI64,
    timeout: Duration,
}

impl Drop for DownstreamSession {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
    }
}

impl DownstreamSession {
    fn open(
        config: &BrokerConfig,
        peer: Peer<RoleServer>,
        operations: &Operations,
        server_name: &str,
    ) -> Result<Self, ErrorData> {
        let connection = operations.enter_connection().ok_or_else(transport_error)?;
        let server_name: Arc<str> = Arc::from(server_name);
        match &config.downstream {
            Downstream::Stdio { program, args } => {
                let mut command = Command::new(program);
                command.args(args);
                let transport = TokioChildProcess::new(command).map_err(|error| {
                    tracing::warn!(%server_name, %error, "failed to spawn downstream");
                    transport_error()
                })?;
                Ok(Self::spawn(
                    transport,
                    peer,
                    config.timeout,
                    connection,
                    server_name,
                ))
            }
            Downstream::Http { url } => {
                let client = reqwest::Client::builder()
                    .connect_timeout(config.timeout)
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .map_err(|_| transport_error())?;
                let transport = StreamableHttpClientTransport::with_client(
                    TraceHttpClient(client),
                    StreamableHttpClientTransportConfig::with_uri(url.clone())
                        .reinit_on_expired_session(false),
                );
                Ok(Self::spawn(
                    transport,
                    peer,
                    config.timeout,
                    connection,
                    server_name,
                ))
            }
        }
    }

    fn spawn<T: Transport<RoleClient> + 'static>(
        mut transport: T,
        upstream: Peer<RoleServer>,
        bound: Duration,
        connection: ConnectionGuard,
        server_name: Arc<str>,
    ) -> Self {
        let (sender, mut receiver) = mpsc::channel(64);
        let reply_sender = sender.clone();
        let (shutdown, mut closed) = oneshot::channel();
        let actor_span = tracing::info_span!("mcp_downstream_session", %server_name);
        tokio::spawn(async move {
            let mut pending = HashMap::<RequestId, (RequestId, oneshot::Sender<Reply>)>::new();
            let mut writes = FuturesUnordered::<BoxFuture<'static, SendReply>>::new();
            let mut cleanup = interval(Duration::from_millis(50));
            loop {
                tokio::select! {
                    _ = &mut closed => break,
                    _ = connection.closing() => break,
                    command = receiver.recv() => {
                        let Some(command) = command else { break; };
                        let (id, message) = match command {
                            BrokerCommand::Request(id, original, request, reply) => {
                                if reply.is_closed() { continue; }
                                pending.insert(id.clone(), (original, reply));
                                (Some(id.clone()), ClientJsonRpcMessage::request(request, id))
                            },
                            BrokerCommand::Wire(mut message) => {
                                if let ClientJsonRpcMessage::Notification(notification) = &mut message
                                    && let ClientNotification::CancelledNotification(cancelled) = &mut notification.notification
                                    && let Some(original) = &cancelled.params.request_id {
                                    if let Some((id, _)) = pending.iter().find(|(_, (inbound, _))| inbound == original) {
                                        cancelled.params.request_id = Some(id.clone());
                                    } else { continue; }
                                }
                                (None, message)
                            },
                        };
                        let send = transport.send(message);
                        let server_name = server_name.clone();
                        writes.push(Box::pin(async move {
                            let result = match timeout(bound, send).await {
                                Ok(Ok(())) => Ok(()),
                                Ok(Err(error)) => { tracing::warn!(%server_name, %error, "downstream send failed"); Err(transport_error()) },
                                Err(_) => Err(timeout_error()),
                            };
                            (id, result)
                        }));
                    }
                    Some((id, result)) = writes.next(), if !writes.is_empty() => {
                        if let Err(error) = result && let Some((_,reply)) = id.and_then(|id| pending.remove(&id)) { let _ = reply.send(Err(error)); }
                    }
                    message = transport.receive() => {
                        match message {
                            Some(ServerJsonRpcMessage::Response(response)) => {
                                if let Some((_,reply)) = pending.remove(&response.id) { let _ = reply.send(Ok(response.result)); }
                            }
                            Some(ServerJsonRpcMessage::Error(error)) => {
                                if let Some((_,reply)) = error.id.and_then(|id| pending.remove(&id)) { let _ = reply.send(Err(error.error)); }
                            }
                            Some(ServerJsonRpcMessage::Notification(notification)) => {
                                let peer = upstream.clone();
                                tokio::spawn(async move {
                                    let _ = timeout(bound, peer.send_notification(notification.notification)).await;
                                });
                            }
                            Some(ServerJsonRpcMessage::Request(request)) => {
                                let peer = upstream.clone();
                                let sender = reply_sender.clone();
                                let server_name = server_name.clone();
                                tokio::spawn(async move {
                                    let response = match timeout(bound, peer.send_request(request.request)).await {
                                        Ok(Ok(result)) => ClientJsonRpcMessage::response(result, request.id),
                                        Ok(Err(error)) => ClientJsonRpcMessage::error(service_error(error, &server_name), Some(request.id)),
                                        Err(_) => ClientJsonRpcMessage::error(timeout_error(), Some(request.id)),
                                    };
                                    let _ = timeout(bound, sender.send(BrokerCommand::Wire(response))).await;
                                });
                            }
                            None => break,
                        }
                    }
                    _ = cleanup.tick() => {
                        let abandoned: Vec<_> = pending.iter().filter_map(|(id, (_, reply))| reply.is_closed().then_some(id.clone())).collect();
                        for id in abandoned {
                            pending.remove(&id);
                            let notification = ClientNotification::CancelledNotification(CancelledNotification::new(CancelledNotificationParam::new(Some(id), Some("Gateway request ended".into()))));
                            let send = transport.send(ClientJsonRpcMessage::notification(notification));
                            writes.push(Box::pin(async move {
                                let _ = timeout(bound, send).await;
                                (None, Ok(()))
                            }));
                        }
                    }
                }
            }
            for (_, (_, reply)) in pending {
                let _ = reply.send(Err(transport_error()));
            }
            drop(writes);
            if !matches!(timeout(bound, transport.close()).await, Ok(Ok(()))) {
                tracing::warn!(%server_name, "downstream transport did not close cleanly");
            }
            drop(transport);
            drop(connection);
        }.instrument(actor_span));
        Self {
            sender,
            shutdown: Some(shutdown),
            next_id: AtomicI64::new(1),
            timeout: bound,
        }
    }

    async fn call(&self, request: ClientRequest, original: RequestId) -> Reply {
        let id = RequestId::Number(self.next_id.fetch_add(1, Ordering::Relaxed));
        let (reply, receive) = oneshot::channel();
        timeout(self.timeout, async {
            self.sender
                .send(BrokerCommand::Request(id, original, request, reply))
                .await
                .map_err(|_| transport_error())?;
            receive.await.map_err(|_| transport_error())?
        })
        .await
        .map_err(|_| timeout_error())?
    }

    async fn notify(&self, notification: ClientNotification) -> Result<(), ErrorData> {
        timeout(
            self.timeout,
            self.sender
                .send(BrokerCommand::Wire(ClientJsonRpcMessage::notification(
                    notification,
                ))),
        )
        .await
        .map_err(|_| timeout_error())?
        .map_err(|_| transport_error())
    }
}

pub struct LensServer {
    config: BrokerConfig,
    session: OnceCell<DownstreamSession>,
    info: OnceCell<ServerConfig>,
    cost: CostAttributor,
    operations: Operations,
}

impl LensServer {
    async fn forward(
        &self,
        mut request: ClientRequest,
        context: RequestContext<RoleServer>,
    ) -> Reply {
        let server_name = self.cost.server_name();
        let _inflight = if matches!(&request, ClientRequest::CallToolRequest(_)) {
            Some(
                self.operations
                    .enter_for(server_name)
                    .map_err(|reason| match reason {
                        AdmissionRejection::ShuttingDown => {
                            ErrorData::new(ErrorCode(-32003), "Gateway is shutting down", None)
                        }
                        AdmissionRejection::GlobalLimit | AdmissionRejection::PerServerLimit => {
                            ErrorData::new(ErrorCode(-32004), "Gateway at capacity", None)
                        }
                    })?,
            )
        } else {
            None
        };
        let mut meta = context.meta.clone();
        let mut cost_call = if let ClientRequest::CallToolRequest(call) = &request {
            let headers = context
                .extensions
                .get::<http::request::Parts>()
                .map(|parts| &parts.headers);
            Some(self.cost.begin(&call.params.name, &meta, headers))
        } else {
            None
        };
        let mut trace = if let ClientRequest::CallToolRequest(call) = &request {
            let session = context
                .extensions
                .get::<http::request::Parts>()
                .and_then(|parts| parts.headers.get("mcp-session-id"))
                .and_then(|value| value.to_str().ok())
                .unwrap_or("unavailable");
            let version = context
                .protocol_version()
                .map(|version| version.to_string())
                .unwrap_or_default();
            Some(ToolSpan::start(
                &self.config.tracer,
                &mut meta,
                session,
                &version,
                &call.params.name,
                server_name,
            ))
        } else {
            None
        };
        let log_span = if let (Some(span), Some(call)) = (&mut trace, &mut cost_call) {
            if let Some(task_id) = call.task_id() {
                span.set_task_id(task_id.as_str());
            }
            let (trace_id, span_id) = span.correlate(call.id());
            let log = tracing::info_span!("mcp_tool_call", %server_name, %trace_id, %span_id, tool_call_id = %call.id());
            call.correlate(trace_id, span_id);
            log
        } else {
            tracing::info_span!("mcp_forward", %server_name, method = %request.method())
        };
        *request.get_meta_mut() = meta;
        let result = async { if matches!(request, ClientRequest::InitializeRequest(_)) {
            match DownstreamSession::open(&self.config, context.peer.clone(), &self.operations, server_name) {
                Ok(session) => match session.call(request, context.id.clone()).await {
                    Ok(result @ ServerResult::InitializeResult(_)) => {
                        if let ServerResult::InitializeResult(info) = &result {
                            if !info.protocol_version.has_initialize()
                                || !ProtocolVersion::KNOWN_VERSIONS.contains(&info.protocol_version)
                            {
                                return Err(ErrorData::invalid_request(
                                    "Downstream negotiated a protocol without a supported initialize lifecycle",
                                    None,
                                ));
                            }
                            let _ = self.info.set(info.clone());
                        }
                        self.session.set(session).map_err(|_| {
                            ErrorData::invalid_request("Session already initialized", None)
                        })?;
                        Ok(result)
                    }
                    Ok(_) => Err(ErrorData::internal_error(
                        "Invalid downstream initialize response",
                        None,
                    )),
                    Err(error) => Err(error),
                },
                Err(error) => Err(error),
            }
        } else {
            match self.session.get() {
                Some(session) if cost_call.is_some() => tokio::select! {
                    biased;
                    _ = self.operations.cancelled() => {
                        self.operations.note_cancelled();
                        tracing::warn!("in-flight tool call cancelled after shutdown grace period");
                        Err(ErrorData::new(ErrorCode(-32003), "Gateway shutdown cancelled tool call", None))
                    }
                    response = session.call(request, context.id.clone()) => response,
                },
                Some(session) => session.call(request, context.id.clone()).await,
                None => Err(ErrorData::invalid_request("Session not initialized", None)),
            }
        }}.instrument(log_span.clone()).await;
        let result = match result {
            Ok(response)
                if cost_call.is_some()
                    && !matches!(
                        response,
                        ServerResult::CallToolResult(_)
                            | ServerResult::InputRequiredResult(_)
                            | ServerResult::CreateTaskResult(_)
                    ) =>
            {
                Err(ErrorData::internal_error(
                    "Unexpected downstream tool result",
                    None,
                ))
            }
            Ok(response) if cost_call.is_some() => {
                limit_tool_result(response, self.operations.max_payload_bytes())
            }
            result => result,
        };
        if let Some(span) = trace {
            let (start, end) = span.finish(&result);
            if let Some(call) = cost_call {
                log_span.in_scope(|| self.cost.submit(call, &result, start, end));
            }
        }
        result
    }

    async fn forward_notification(
        &self,
        mut notification: ClientNotification,
        context: NotificationContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        *notification.get_meta_mut() = context.meta;
        match self.session.get() {
            Some(session) => session.notify(notification).await,
            None => Err(ErrorData::invalid_request("Session not initialized", None)),
        }
    }
}

macro_rules! forward_typed {
    ($fn:ident, $param:ty, $req:ident, $res:ty) => {
        async fn $fn(
            &self,
            params: $param,
            context: RequestContext<RoleServer>,
        ) -> Result<$res, ErrorData> {
            let request = ClientRequest::$req($req::new(params));
            let result = self.forward(request, context).await?;
            serde_json::from_value(
                serde_json::to_value(result)
                    .map_err(|_| ErrorData::internal_error("Invalid downstream result", None))?,
            )
            .map_err(|_| ErrorData::internal_error("Unexpected downstream result", None))
        }
    };
}
macro_rules! forward_list {
    ($fn:ident, $req:ident, $res:ty) => {
        async fn $fn(
            &self,
            params: Option<PaginatedRequestParams>,
            context: RequestContext<RoleServer>,
        ) -> Result<$res, ErrorData> {
            let request = ClientRequest::$req(params.map($req::with_param).unwrap_or_default());
            let result = self.forward(request, context).await?;
            serde_json::from_value(
                serde_json::to_value(result)
                    .map_err(|_| ErrorData::internal_error("Invalid downstream result", None))?,
            )
            .map_err(|_| ErrorData::internal_error("Unexpected downstream result", None))
        }
    };
}
macro_rules! forward_ack {
    ($fn:ident, $param:ty, $req:ident) => {
        async fn $fn(
            &self,
            params: $param,
            context: RequestContext<RoleServer>,
        ) -> Result<(), ErrorData> {
            self.forward(ClientRequest::$req($req::new(params)), context)
                .await
                .map(|_| ())
        }
    };
}
#[allow(deprecated)]
impl ServerHandler for LensServer {
    fn get_info(&self) -> ServerConfig {
        self.info.get().cloned().unwrap_or_else(|| {
            ServerConfig::new(ServerCapabilities::default())
                .with_server_info(Implementation::new("mcp-lens", env!("CARGO_PKG_VERSION")))
                .with_protocol_version(ProtocolVersion::V_2025_11_25)
        })
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        if let Some(info) = self.info.get() {
            return Cow::Owned(vec![info.protocol_version.clone()]);
        }
        Cow::Owned(
            ProtocolVersion::KNOWN_VERSIONS
                .iter()
                .filter(|version| version.has_initialize())
                .cloned()
                .collect(),
        )
    }

    forward_typed!(
        initialize,
        InitializeRequestParams,
        InitializeRequest,
        InitializeResult
    );
    forward_typed!(
        complete,
        CompleteRequestParams,
        CompleteRequest,
        CompleteResult
    );

    async fn get_prompt(
        &self,
        params: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        match self
            .forward(
                ClientRequest::GetPromptRequest(GetPromptRequest::new(params)),
                context,
            )
            .await?
        {
            ServerResult::GetPromptResult(result) => Ok(result.into()),
            ServerResult::InputRequiredResult(result) => Ok(result.into()),
            _ => Err(ErrorData::internal_error(
                "Unexpected downstream prompt result",
                None,
            )),
        }
    }
    async fn read_resource(
        &self,
        params: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        match self
            .forward(
                ClientRequest::ReadResourceRequest(ReadResourceRequest::new(params)),
                context,
            )
            .await?
        {
            ServerResult::ReadResourceResult(result) => Ok(result.into()),
            ServerResult::InputRequiredResult(result) => Ok(result.into()),
            _ => Err(ErrorData::internal_error(
                "Unexpected downstream resource result",
                None,
            )),
        }
    }
    async fn call_tool(
        &self,
        params: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        match self
            .forward(
                ClientRequest::CallToolRequest(CallToolRequest::new(params)),
                context,
            )
            .await?
        {
            ServerResult::CallToolResult(result) => Ok(result.into()),
            ServerResult::InputRequiredResult(result) => Ok(result.into()),
            ServerResult::CreateTaskResult(result) => Ok(result.into()),
            _ => Err(ErrorData::internal_error(
                "Unexpected downstream tool result",
                None,
            )),
        }
    }
    forward_typed!(get_task, GetTaskParams, GetTaskRequest, GetTaskResult);
    forward_typed!(
        get_skill,
        GetSkillRequestParams,
        GetSkillRequest,
        GetSkillResult
    );
    forward_typed!(
        read_resource_directory,
        ReadResourceDirectoryRequestParams,
        ReadResourceDirectoryRequest,
        ReadResourceDirectoryResult
    );
    forward_list!(list_tools, ListToolsRequest, ListToolsResult);
    forward_list!(list_prompts, ListPromptsRequest, ListPromptsResult);
    forward_list!(list_resources, ListResourcesRequest, ListResourcesResult);
    forward_list!(
        list_resource_templates,
        ListResourceTemplatesRequest,
        ListResourceTemplatesResult
    );
    forward_list!(list_skills, ListSkillsRequest, ListSkillsResult);
    forward_ack!(set_level, SetLevelRequestParams, SetLevelRequest);
    forward_ack!(subscribe, SubscribeRequestParams, SubscribeRequest);
    forward_ack!(unsubscribe, UnsubscribeRequestParams, UnsubscribeRequest);
    forward_ack!(update_task, UpdateTaskParams, UpdateTaskRequest);
    forward_ack!(cancel_task, CancelTaskParams, CancelTaskRequest);

    async fn ping(&self, context: RequestContext<RoleServer>) -> Result<(), ErrorData> {
        self.forward(ClientRequest::PingRequest(PingRequest::default()), context)
            .await
            .map(|_| ())
    }
    async fn discover(
        &self,
        context: RequestContext<RoleServer>,
    ) -> Result<DiscoverResult, ErrorData> {
        let result = self
            .forward(
                ClientRequest::DiscoverRequest(DiscoverRequest::default()),
                context,
            )
            .await?;
        serde_json::from_value(
            serde_json::to_value(result)
                .map_err(|_| ErrorData::internal_error("Invalid downstream result", None))?,
        )
        .map_err(|_| ErrorData::internal_error("Unexpected downstream result", None))
    }
    async fn on_custom_request(
        &self,
        request: CustomRequest,
        context: RequestContext<RoleServer>,
    ) -> Result<CustomResult, ErrorData> {
        let result = self
            .forward(ClientRequest::CustomRequest(request), context)
            .await?;
        Ok(CustomResult::new(serde_json::to_value(result).map_err(
            |_| ErrorData::internal_error("Invalid downstream result", None),
        )?))
    }
    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        let _ = self
            .forward_notification(
                ClientNotification::InitializedNotification(InitializedNotification::default()),
                context,
            )
            .await;
    }
    async fn on_roots_list_changed(&self, context: NotificationContext<RoleServer>) {
        let _ = self
            .forward_notification(
                ClientNotification::RootsListChangedNotification(
                    RootsListChangedNotification::default(),
                ),
                context,
            )
            .await;
    }
    async fn on_progress(
        &self,
        params: ProgressNotificationParam,
        context: NotificationContext<RoleServer>,
    ) {
        let _ = self
            .forward_notification(
                ClientNotification::ProgressNotification(ProgressNotification::new(params)),
                context,
            )
            .await;
    }
    async fn on_cancelled(
        &self,
        params: CancelledNotificationParam,
        context: NotificationContext<RoleServer>,
    ) {
        let _ = self
            .forward_notification(
                ClientNotification::CancelledNotification(CancelledNotification::new(params)),
                context,
            )
            .await;
    }
    async fn on_custom_notification(
        &self,
        notification: CustomNotification,
        context: NotificationContext<RoleServer>,
    ) {
        let _ = self
            .forward_notification(
                ClientNotification::CustomNotification(notification),
                context,
            )
            .await;
    }
}

pub fn streamable_http(
    config: BrokerConfig,
    cost: CostAttributor,
) -> StreamableHttpService<LensServer, LocalSessionManager> {
    streamable_http_with_operations(config, cost, Operations::default())
}

pub fn streamable_http_with_operations(
    config: BrokerConfig,
    cost: CostAttributor,
    operations: Operations,
) -> StreamableHttpService<LensServer, LocalSessionManager> {
    let cost = cost.with_operations(operations.clone());
    StreamableHttpService::new(
        move || {
            Ok(LensServer {
                config: config.clone(),
                session: OnceCell::new(),
                info: OnceCell::new(),
                cost: cost.clone(),
                operations: operations.clone(),
            })
        },
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_budget_accepts_exact_boundary_and_rejects_one_byte_more() {
        let limit = crate::operations::DEFAULT_MAX_PAYLOAD_BYTES;
        let response: ServerResult = serde_json::from_value(serde_json::json!({
            "content": [{"type": "text", "text": ""}]
        }))
        .unwrap();
        let overhead = serde_json::to_vec(&response).unwrap().len();
        let response: ServerResult = serde_json::from_value(serde_json::json!({
            "content": [{"type": "text", "text": "x".repeat(limit - overhead)}]
        }))
        .unwrap();
        assert_eq!(serde_json::to_vec(&response).unwrap().len(), limit);
        assert!(limit_tool_result(response.clone(), limit).is_ok());
        let error = limit_tool_result(response, limit - 1).unwrap_err();
        assert_eq!(error.code, ErrorCode(-32005));
        assert_eq!(
            error.message,
            "Downstream tool result exceeds maximum payload size"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn hanging_request_expires_at_configured_deadline() {
        let bound = Duration::from_millis(73);
        let (sender, mut receiver) = mpsc::channel(1);
        let session = DownstreamSession {
            sender,
            shutdown: None,
            next_id: AtomicI64::new(1),
            timeout: bound,
        };
        let task = tokio::spawn(async move {
            let request = receiver.recv().await.unwrap();
            std::future::pending::<()>().await;
            drop(request);
        });
        let start = tokio::time::Instant::now();
        let error = session
            .call(
                ClientRequest::PingRequest(PingRequest::default()),
                RequestId::Number(7),
            )
            .await
            .unwrap_err();
        assert_eq!(tokio::time::Instant::now() - start, bound);
        assert_eq!(error.code, ErrorCode(-32001));
        assert_eq!(error.message, "Downstream request timed out");
        task.abort();
    }
}

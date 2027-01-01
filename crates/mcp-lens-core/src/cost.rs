use crate::operations::Operations;
use crate::pricing::{CostAnnotation, CostSource, PricingError, PricingModel, compute_cost};
use async_trait::async_trait;
use http::HeaderMap;
use rmcp::model::{ErrorData, RequestMetaObject, ServerResult};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use thiserror::Error;
use tokio::{
    sync::{Mutex, watch},
    time::timeout,
};
use tracing::Instrument;

const OBSERVABILITY_DEADLINE: Duration = Duration::from_millis(100);
const ZERO_MODEL: PricingModel = PricingModel::Fixed {
    cost_micro_cents: 0,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallerIdentity {
    pub subject: String,
    pub email: Option<String>,
    pub role: Option<String>,
}

impl CallerIdentity {
    fn valid_field(value: &str, max_bytes: usize) -> bool {
        !value.is_empty() && value.len() <= max_bytes && value.bytes().all(|b| b.is_ascii_graphic())
    }

    pub fn valid_subject(value: &str) -> bool {
        Self::valid_field(value, 255)
    }

    pub fn valid_email(value: &str) -> bool {
        Self::valid_field(value, 254)
            && value.split_once('@').is_some_and(|(local, domain)| {
                !local.is_empty() && !domain.is_empty() && !domain.contains('@')
            })
    }

    pub fn valid_role(value: &str) -> bool {
        Self::valid_field(value, 128)
    }

    pub fn extract(identity: Option<&Value>, headers: Option<&HeaderMap>) -> Self {
        if let Some(object) = identity.and_then(Value::as_object) {
            let field = |name: &str, validate: fn(&str) -> bool| {
                object
                    .get(name)
                    .and_then(Value::as_str)
                    .filter(|value| validate(value))
                    .map(str::to_owned)
            };
            return Self {
                subject: field("subject", Self::valid_subject)
                    .unwrap_or_else(|| "anonymous".into()),
                email: field("email", Self::valid_email),
                role: field("role", Self::valid_role),
            };
        }
        let field = |name: &str, validate: fn(&str) -> bool| {
            headers
                .and_then(|headers| headers.get(name))
                .and_then(|value| value.to_str().ok())
                .filter(|value| validate(value))
                .map(str::to_owned)
        };
        Self {
            subject: field("x-caller-subject", Self::valid_subject)
                .unwrap_or_else(|| "anonymous".into()),
            email: field("x-caller-email", Self::valid_email),
            role: field("x-caller-role", Self::valid_role),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallStatus {
    Ok,
    Error,
    Timeout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostEvent {
    pub tool_call_id: String,
    pub trace_id: Option<String>,
    pub span_id: Option<String>,
    pub server_name: String,
    pub tool_name: String,
    pub caller: CallerIdentity,
    pub pricing_model: Option<PricingModel>,
    pub cost_source: CostSource,
    pub cost_micro_cents: i64,
    pub timestamp: i64,
    pub latency_ms: u64,
    pub status: CallStatus,
    pub tenant_id: String,
}

/// An optional opaque client-provided task correlation identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskId(String);

impl TaskId {
    pub fn parse(value: &str) -> Option<Self> {
        if value.is_empty()
            || value.len() > 128
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        {
            return None;
        }
        Some(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Error)]
pub enum CostError {
    #[error("pricing configuration error: {0}")]
    PricingConfig(String),
    #[error("cost sink error: {0}")]
    Sink(String),
}

#[async_trait]
pub trait CostSink: Send + Sync {
    async fn record(&self, event: CostEvent) -> Result<(), CostError>;

    /// Existing sinks without task support continue to record the original event.
    async fn record_with_task_id(
        &self,
        event: CostEvent,
        _task_id: Option<&TaskId>,
    ) -> Result<(), CostError> {
        self.record(event).await
    }
}

#[async_trait]
pub trait PricingConfigSource: Send + Sync {
    async fn resolve(&self, server_name: &str) -> Result<Option<PricingModel>, CostError>;
    async fn resolve_tool(
        &self,
        server_name: &str,
        _tool_name: &str,
    ) -> Result<Option<PricingModel>, CostError> {
        self.resolve(server_name).await
    }
}

pub struct InMemoryPricingConfigSource {
    models: HashMap<String, PricingModel>,
}

impl InMemoryPricingConfigSource {
    pub fn new(models: HashMap<String, PricingModel>) -> Self {
        Self { models }
    }
}

#[async_trait]
impl PricingConfigSource for InMemoryPricingConfigSource {
    async fn resolve(&self, server_name: &str) -> Result<Option<PricingModel>, CostError> {
        Ok(self.models.get(server_name).cloned())
    }
}

pub struct InMemoryCostSink {
    events: Mutex<Vec<CostEvent>>,
    recorded: watch::Sender<usize>,
}

impl Default for InMemoryCostSink {
    fn default() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
            recorded: watch::channel(0).0,
        }
    }
}

impl InMemoryCostSink {
    pub async fn events(&self) -> Vec<CostEvent> {
        self.events.lock().await.clone()
    }

    pub async fn wait_for_count(&self, count: usize) -> Result<(), CostError> {
        let mut recorded = self.recorded.subscribe();
        loop {
            if *recorded.borrow_and_update() >= count {
                return Ok(());
            }
            recorded
                .changed()
                .await
                .map_err(|_| CostError::Sink("recording channel closed".into()))?;
        }
    }
}

#[async_trait]
impl CostSink for InMemoryCostSink {
    async fn record(&self, event: CostEvent) -> Result<(), CostError> {
        let mut events = self.events.lock().await;
        events.push(event);
        self.recorded.send_replace(events.len());
        Ok(())
    }
}

pub struct TracingCostSink;

#[async_trait]
impl CostSink for TracingCostSink {
    async fn record(&self, event: CostEvent) -> Result<(), CostError> {
        tracing::info!(?event, "MCP tool cost event");
        Ok(())
    }
}

#[derive(Clone)]
pub struct CostAttributor {
    server_name: Arc<str>,
    pricing: Arc<dyn PricingConfigSource>,
    sink: Arc<dyn CostSink>,
    pending: Arc<watch::Sender<usize>>,
    operations: Option<Operations>,
    sink_deadline: Duration,
}

pub(crate) struct CostCall {
    tool_call_id: String,
    tool_name: String,
    task_id: Option<TaskId>,
    caller: CallerIdentity,
    trace_id: Option<String>,
    span_id: Option<String>,
}

impl CostCall {
    pub(crate) fn id(&self) -> &str {
        &self.tool_call_id
    }
    pub(crate) fn task_id(&self) -> Option<&TaskId> {
        self.task_id.as_ref()
    }
    pub(crate) fn correlate(&mut self, trace_id: String, span_id: String) {
        self.trace_id = Some(trace_id);
        self.span_id = Some(span_id);
    }
}

struct Observation {
    call: CostCall,
    annotation: CostAnnotation,
    start: SystemTime,
    end: SystemTime,
    status: CallStatus,
}

struct InFlight(Arc<watch::Sender<usize>>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

fn epoch_millis(time: SystemTime) -> Result<i64, PricingError> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).map_err(|_| PricingError::Overflow),
        Err(error) => i64::try_from(error.duration().as_millis())
            .map(|value| -value)
            .map_err(|_| PricingError::Overflow),
    }
}

fn span_duration_ms(start: SystemTime, end: SystemTime) -> Result<u64, PricingError> {
    match end.duration_since(start) {
        Ok(duration) => u64::try_from(duration.as_millis()).map_err(|_| PricingError::Overflow),
        Err(error) => match i64::try_from(error.duration().as_millis()) {
            Ok(value) => Err(PricingError::NegativeDuration(-value.max(1))),
            Err(_) => Err(PricingError::Overflow),
        },
    }
}

impl CostAttributor {
    pub fn new(
        server_name: impl Into<Arc<str>>,
        pricing: Arc<dyn PricingConfigSource>,
        sink: Arc<dyn CostSink>,
    ) -> Self {
        Self {
            server_name: server_name.into(),
            pricing,
            sink,
            pending: Arc::new(watch::channel(0).0),
            operations: None,
            sink_deadline: OBSERVABILITY_DEADLINE,
        }
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    pub fn with_sink_deadline(mut self, deadline: Duration) -> Self {
        self.sink_deadline = deadline;
        self
    }

    pub fn with_operations(mut self, operations: Operations) -> Self {
        self.operations = Some(operations);
        self
    }

    pub fn transient(server_name: impl Into<Arc<str>>) -> Self {
        let server_name = server_name.into();
        let pricing = InMemoryPricingConfigSource::new(HashMap::from([(
            server_name.to_string(),
            ZERO_MODEL,
        )]));
        Self::new(server_name, Arc::new(pricing), Arc::new(TracingCostSink))
    }

    pub(crate) fn begin(
        &self,
        tool_name: &str,
        meta: &RequestMetaObject,
        headers: Option<&HeaderMap>,
    ) -> CostCall {
        CostCall {
            tool_call_id: uuid::Uuid::new_v4().to_string(),
            tool_name: tool_name.into(),
            task_id: meta
                .get("task_id")
                .and_then(Value::as_str)
                .and_then(TaskId::parse),
            caller: CallerIdentity::extract(meta.get("identity"), headers),
            trace_id: None,
            span_id: None,
        }
    }

    pub(crate) fn submit(
        &self,
        call: CostCall,
        result: &Result<ServerResult, ErrorData>,
        start: SystemTime,
        end: SystemTime,
    ) {
        let (cost, status) = match result {
            Ok(ServerResult::CallToolResult(result)) => (
                result.meta.as_ref().and_then(|meta| meta.get("cost")),
                if result.is_error == Some(true) {
                    CallStatus::Error
                } else {
                    CallStatus::Ok
                },
            ),
            Ok(ServerResult::InputRequiredResult(result)) => (
                result.meta.as_ref().and_then(|meta| meta.get("cost")),
                CallStatus::Ok,
            ),
            Ok(ServerResult::CreateTaskResult(result)) => (
                result.meta.as_ref().and_then(|meta| meta.get("cost")),
                CallStatus::Ok,
            ),
            Ok(ServerResult::CustomResult(result)) => (
                result.0.get("_meta").and_then(|meta| meta.get("cost")),
                CallStatus::Ok,
            ),
            Ok(_) => (None, CallStatus::Ok),
            Err(error)
                if error.code.0 == -32001
                    && error.message == "Downstream request timed out"
                    && error.data.is_none() =>
            {
                (None, CallStatus::Timeout)
            }
            Err(_) => (None, CallStatus::Error),
        };
        let annotation = CostAnnotation::parse(cost, &self.server_name, &call.tool_name);
        let observation = Observation {
            call,
            annotation,
            start,
            end,
            status,
        };
        self.pending.send_modify(|count| *count += 1);
        let flight = InFlight(self.pending.clone());
        let attributor = self.clone();
        tokio::spawn(
            async move {
                let _flight = flight;
                attributor.record_observation(observation).await;
            }
            .instrument(tracing::Span::current()),
        );
    }

    pub async fn drain(&self) {
        let mut pending = self.pending.subscribe();
        while *pending.borrow_and_update() != 0 {
            if pending.changed().await.is_err() {
                break;
            }
        }
    }

    async fn record_observation(&self, observation: Observation) {
        let Observation {
            call,
            annotation,
            start,
            end,
            status,
        } = observation;
        let model = match timeout(
            OBSERVABILITY_DEADLINE,
            self.pricing
                .resolve_tool(&self.server_name, &call.tool_name),
        )
        .await
        {
            Ok(Ok(Some(model))) => model,
            Ok(Ok(None)) => {
                tracing::warn!(server_name = %self.server_name, tool_name = %call.tool_name, "no pricing model configured; using zero fixed rate");
                ZERO_MODEL
            }
            Ok(Err(error)) => {
                tracing::warn!(server_name = %self.server_name, tool_name = %call.tool_name, %error, "pricing source failed; using zero fixed rate");
                ZERO_MODEL
            }
            Err(_) => {
                tracing::warn!(server_name = %self.server_name, tool_name = %call.tool_name, "pricing source timed out; using zero fixed rate");
                ZERO_MODEL
            }
        };
        let latency = span_duration_ms(start, end);
        let timestamp = epoch_millis(end);
        let computed = latency.as_ref().map_err(Clone::clone).and_then(|latency| {
            timestamp.as_ref().map_err(Clone::clone)?;
            compute_cost(&model, Some(&annotation), *latency, &call.tool_name)
        });
        let (cost_micro_cents, cost_source, pricing_model) = match computed {
            Ok(cost) => cost,
            Err(error) => {
                tracing::warn!(server_name = %self.server_name, tool_name = %call.tool_name, %error, "cost computation failed; recording zero cost");
                (0, CostSource::PricingModel, Some(model))
            }
        };
        let event = CostEvent {
            tool_call_id: call.tool_call_id,
            trace_id: call.trace_id,
            span_id: call.span_id,
            server_name: self.server_name.to_string(),
            tool_name: call.tool_name,
            caller: call.caller,
            pricing_model,
            cost_source,
            cost_micro_cents,
            timestamp: timestamp.unwrap_or(0),
            latency_ms: latency.unwrap_or(0),
            status,
            tenant_id: "default".into(),
        };
        if let Some(operations) = &self.operations {
            operations.record(&event);
        }
        match timeout(
            self.sink_deadline,
            self.sink
                .record_with_task_id(event.clone(), call.task_id.as_ref()),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(server_name = %event.server_name, tool_name = %event.tool_name, tool_call_id = %event.tool_call_id, %error, "cost sink rejected event")
            }
            Err(_) => {
                tracing::warn!(server_name = %event.server_name, tool_name = %event.tool_name, tool_call_id = %event.tool_call_id, "cost sink timed out")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn identity_precedence_and_missing_fields() {
        let mut headers = HeaderMap::new();
        headers.insert("x-caller-subject", "header-subject".parse().unwrap());
        headers.insert("x-caller-email", "header@example.test".parse().unwrap());
        headers.insert("x-caller-role", "header-role".parse().unwrap());
        assert_eq!(
            CallerIdentity::extract(None, None),
            CallerIdentity {
                subject: "anonymous".into(),
                email: None,
                role: None
            }
        );
        assert_eq!(
            CallerIdentity::extract(None, Some(&headers)).subject,
            "header-subject"
        );
        assert_eq!(
            CallerIdentity::extract(
                Some(&json!({"subject":"","email":"meta@example.test"})),
                Some(&headers)
            ),
            CallerIdentity {
                subject: "anonymous".into(),
                email: Some("meta@example.test".into()),
                role: None
            }
        );
        assert_eq!(
            CallerIdentity::extract(
                Some(&json!({"subject":"meta-subject","role":"reader"})),
                Some(&headers)
            )
            .subject,
            "meta-subject"
        );
    }

    #[test]
    fn identity_bounds_reject_whitespace_controls_and_malformed_fields() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-caller-subject",
            "oidc|svc:agent/example".parse().unwrap(),
        );
        headers.insert("x-caller-email", "header@example.test".parse().unwrap());
        headers.insert("x-caller-role", "team:reader".parse().unwrap());
        let value = json!({
            "subject": "s".repeat(255),
            "email": format!("{}@x", "e".repeat(252)),
            "role": "r".repeat(128)
        });
        let identity = CallerIdentity::extract(Some(&value), Some(&headers));
        assert_eq!(identity.subject.len(), 255);
        assert_eq!(identity.email.unwrap().len(), 254);
        assert_eq!(identity.role.unwrap().len(), 128);
        for bad_subject in [
            json!("s".repeat(256)),
            json!(""),
            json!("a b"),
            json!("a\n"),
            json!("a\u{0000}"),
            json!("é"),
            json!(42),
        ] {
            let identity = CallerIdentity::extract(
                Some(&json!({
                    "subject": bad_subject, "email": "valid@example.test", "role": "admin"
                })),
                Some(&headers),
            );
            assert_eq!(identity.subject, "anonymous");
            assert_eq!(identity.email.as_deref(), Some("valid@example.test"));
            assert_eq!(identity.role.as_deref(), Some("admin"));
        }
        for bad_email in [
            format!("{}@x", "e".repeat(253)),
            "@domain".into(),
            "local@".into(),
            "local@@domain".into(),
            "local domain@example.test".into(),
            "no-at".into(),
        ] {
            let identity = CallerIdentity::extract(
                Some(&json!({
                    "subject": "valid", "email": bad_email, "role": "r".repeat(129)
                })),
                Some(&headers),
            );
            assert_eq!(identity.subject, "valid");
            assert_eq!(identity.email, None);
            assert_eq!(identity.role, None);
        }
        let identity = CallerIdentity::extract(Some(&json!(null)), Some(&headers));
        assert_eq!(identity.subject, "oidc|svc:agent/example");
        assert_eq!(identity.email.as_deref(), Some("header@example.test"));
        assert_eq!(identity.role.as_deref(), Some("team:reader"));
        headers.insert("x-caller-subject", "s".repeat(256).parse().unwrap());
        headers.insert("x-caller-email", "a@@b".parse().unwrap());
        headers.insert("x-caller-role", "reader writer".parse().unwrap());
        let identity = CallerIdentity::extract(None, Some(&headers));
        assert_eq!(identity.subject, "anonymous");
        assert_eq!(identity.email, None);
        assert_eq!(identity.role, None);
    }

    #[tokio::test]
    async fn fixed_event_timing_and_zero_cost_on_pricing_error() {
        let sink = Arc::new(InMemoryCostSink::default());
        let model = PricingModel::Token {
            prompt_rate_per_million_micro_cents: 1,
            completion_rate_per_million_micro_cents: 1,
        };
        let source = Arc::new(InMemoryPricingConfigSource::new(HashMap::from([(
            "server".into(),
            model.clone(),
        )])));
        let attributor = CostAttributor::new("server", source, sink.clone());
        let start = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let end = start + Duration::from_millis(5001);
        let call = attributor.begin("echo", &RequestMetaObject::new(), None);
        attributor.submit(call, &Ok(ServerResult::empty(())), start, end);
        attributor.drain().await;
        let events = sink.events().await;
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.timestamp, 1_700_000_005_001);
        assert_eq!(event.latency_ms, 5001);
        assert_eq!(event.caller.subject, "anonymous");
        assert_eq!(event.cost_micro_cents, 0);
        assert_eq!(event.cost_source, CostSource::PricingModel);
        assert_eq!(event.pricing_model, Some(model));
        assert_eq!(event.tenant_id, "default");
        assert_eq!(event.status, CallStatus::Ok);
        assert_eq!(
            uuid::Uuid::parse_str(&event.tool_call_id)
                .unwrap()
                .get_version_num(),
            4
        );
    }
}

#[cfg(test)]
mod task_id_tests {
    use super::TaskId;

    #[test]
    fn task_id_validation_is_bounded_and_opaque() {
        for valid in ["request-7", "abc_123", "task:1.2"] {
            assert_eq!(TaskId::parse(valid).unwrap().as_str(), valid);
        }
        assert!(TaskId::parse(&"x".repeat(128)).is_some());
        for invalid in [
            "",
            "with space",
            "a/b",
            "user@example.com",
            "line\nfeed",
            "non-ascii-\u{00e9}",
        ] {
            assert!(TaskId::parse(invalid).is_none());
        }
        assert!(TaskId::parse(&"x".repeat(129)).is_none());
    }
}

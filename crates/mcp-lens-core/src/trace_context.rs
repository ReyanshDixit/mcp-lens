use opentelemetry::{
    Context, KeyValue,
    trace::{
        Span, SpanContext, SpanId, SpanKind, Status, TraceContextExt, TraceFlags, TraceId,
        TraceState, Tracer,
    },
};
use opentelemetry_sdk::trace::SdkTracer;
use rmcp::model::{ErrorData, RequestMetaObject, ServerResult};
use std::{
    str::FromStr,
    time::{Instant, SystemTime},
};

pub fn parse_traceparent(value: &str) -> Option<SpanContext> {
    let mut parts = value.split('-');
    let (version, trace, span, flags) =
        (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if version.len() != 2
        || trace.len() != 32
        || span.len() != 16
        || flags.len() != 2
        || ![version, trace, span, flags].iter().all(|part| {
            part.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        })
    {
        return None;
    }
    let version = u8::from_str_radix(version, 16).ok()?;
    if version == 0xff || (version == 0 && parts.next().is_some()) {
        return None;
    }
    let trace_id = TraceId::from_hex(trace).ok()?;
    let span_id = SpanId::from_hex(span).ok()?;
    if trace_id == TraceId::INVALID || span_id == SpanId::INVALID {
        return None;
    }
    Some(SpanContext::new(
        trace_id,
        span_id,
        TraceFlags::new(u8::from_str_radix(flags, 16).ok()?),
        true,
        TraceState::default(),
    ))
}

pub(crate) struct ToolSpan {
    span: opentelemetry_sdk::trace::Span,
    finished: bool,
    started_at: SystemTime,
    monotonic_start: Instant,
}

impl ToolSpan {
    pub(crate) fn start(
        tracer: &SdkTracer,
        meta: &mut RequestMetaObject,
        session: &str,
        protocol: &str,
        tool: &str,
        server_name: &str,
    ) -> Self {
        Self::start_at_for_server(
            tracer,
            meta,
            session,
            protocol,
            tool,
            server_name,
            SystemTime::now(),
        )
    }

    #[cfg(test)]
    fn start_at(
        tracer: &SdkTracer,
        meta: &mut RequestMetaObject,
        session: &str,
        protocol: &str,
        tool: &str,
        start: SystemTime,
    ) -> Self {
        Self::start_at_for_server(tracer, meta, session, protocol, tool, "fixture", start)
    }

    fn start_at_for_server(
        tracer: &SdkTracer,
        meta: &mut RequestMetaObject,
        session: &str,
        protocol: &str,
        tool: &str,
        server_name: &str,
        start: SystemTime,
    ) -> Self {
        let monotonic_start = Instant::now();
        let mut parent = Context::new();
        if let Some(raw) = meta.get("traceparent") {
            match raw.as_str().and_then(parse_traceparent) {
                Some(parsed) => {
                    let state = meta
                        .get_tracestate()
                        .and_then(|value| TraceState::from_str(value).ok())
                        .unwrap_or_default();
                    parent = parent.with_remote_span_context(SpanContext::new(
                        parsed.trace_id(),
                        parsed.span_id(),
                        parsed.trace_flags(),
                        true,
                        state,
                    ));
                }
                None => {
                    tracing::warn!(%server_name, "invalid MCP traceparent; starting a root span")
                }
            }
        }
        let span = tracer
            .span_builder(format!("tools/call {tool}"))
            .with_kind(SpanKind::Server)
            .with_start_time(start)
            .with_attributes([
                KeyValue::new("mcp.method.name", "tools/call"),
                KeyValue::new("mcp.session.id", session.to_owned()),
                KeyValue::new("mcp.protocol.version", protocol.to_owned()),
                KeyValue::new("mcp.tool.name", tool.to_owned()),
                KeyValue::new("server.name", server_name.to_owned()),
            ])
            .start_with_context(tracer, &parent);
        let context = span.span_context();
        meta.set_traceparent(format!(
            "00-{}-{}-{:02x}",
            context.trace_id(),
            context.span_id(),
            context.trace_flags().to_u8()
        ));
        let state = context.trace_state().header();
        if state.is_empty() {
            meta.remove("tracestate");
        } else {
            meta.set_tracestate(state);
        }
        if let Some(value) = meta.get("baggage")
            && !value
                .as_str()
                .is_some_and(|value| http::HeaderValue::from_str(value).is_ok())
        {
            tracing::warn!(%server_name, "invalid MCP baggage; omitting it");
            meta.remove("baggage");
        }
        Self {
            span,
            finished: false,
            started_at: start,
            monotonic_start,
        }
    }

    pub(crate) fn set_task_id(&mut self, task_id: &str) {
        self.span
            .set_attribute(KeyValue::new("mcp.task.id", task_id.to_owned()));
    }

    pub(crate) fn correlate(&mut self, tool_call_id: &str) -> (String, String) {
        self.span
            .set_attribute(KeyValue::new("mcp.tool.call.id", tool_call_id.to_owned()));
        let context = self.span.span_context();
        (
            context.trace_id().to_string(),
            context.span_id().to_string(),
        )
    }

    pub(crate) fn finish(
        self,
        result: &Result<ServerResult, ErrorData>,
    ) -> (SystemTime, SystemTime) {
        let start = self.started_at;
        let end = self.monotonic_end();
        self.finish_at(result, end);
        (start, end)
    }

    fn monotonic_end(&self) -> SystemTime {
        self.started_at
            .checked_add(self.monotonic_start.elapsed())
            .unwrap_or(self.started_at)
    }

    fn finish_at(mut self, result: &Result<ServerResult, ErrorData>, end: SystemTime) {
        match result {
            Err(error) => {
                self.span
                    .set_attribute(KeyValue::new("error.type", error.code.0.to_string()));
                self.span.set_attribute(KeyValue::new(
                    "rpc.jsonrpc.error_code",
                    i64::from(error.code.0),
                ));
                self.span
                    .set_status(Status::error(error.message.to_string()));
            }
            Ok(ServerResult::CallToolResult(result)) if result.is_error == Some(true) => {
                self.span
                    .set_attribute(KeyValue::new("error.type", "tool_error"));
                self.span
                    .set_status(Status::error("Downstream tool reported an error"));
            }
            Ok(_) => self.span.set_status(Status::Ok),
        }
        self.span.end_with_timestamp(end);
        self.finished = true;
    }
}

impl Drop for ToolSpan {
    fn drop(&mut self) {
        if !self.finished {
            self.span
                .set_attribute(KeyValue::new("error.type", "cancelled"));
            self.span
                .set_status(Status::error("Gateway request cancelled"));
            self.span.end_with_timestamp(self.monotonic_end());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_w3c_v00_and_rejects_invalid_ids() {
        let valid = "00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-01";
        let context = parse_traceparent(valid).expect("valid W3C traceparent");
        assert_eq!(
            context.trace_id().to_string(),
            "0af7651916cd43dd8448eb211c80319c"
        );
        assert_eq!(context.span_id().to_string(), "00f067aa0ba902b7");
        for invalid in [
            "",
            "00",
            "00-0af7651916cd43dd8448eb211c80319c-01",
            "00-0af7651916cd43dd8448eb211c80319-00f067aa0ba902b7-01",
            "00-0af7651916cd43dd8448eb211c80319z-00f067aa0ba902b7-01",
            "00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902bg-01",
            "00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-0g",
            "00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b-01",
            "00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-0",
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
            "00-0af7651916cd43dd8448eb211c80319c-0000000000000000-01",
            "ff-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-01",
        ] {
            assert!(parse_traceparent(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn future_traceparent_versions_preserve_standard_fields() {
        let fields = "0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-01";
        let expected = parse_traceparent(&format!("00-{fields}")).unwrap();
        for value in [
            format!("01-{fields}"),
            format!("fe-{fields}-future-extension"),
        ] {
            let parsed = parse_traceparent(&value).unwrap();
            assert_eq!(parsed.trace_id(), expected.trace_id());
            assert_eq!(parsed.span_id(), expected.span_id());
            assert_eq!(parsed.trace_flags(), expected.trace_flags());
            assert!(parsed.is_remote());
        }
        for value in [
            format!("00-{fields}-future-extension"),
            format!("ff-{fields}"),
            format!("ff-{fields}-future-extension"),
            format!("fg-{fields}"),
            format!("1-{fields}"),
            format!("01-{fields}extra"),
            "01-00000000000000000000000000000000-00f067aa0ba902b7-01-extra".to_owned(),
            "01-0af7651916cd43dd8448eb211c80319c-0000000000000000-01-extra".to_owned(),
        ] {
            assert!(parse_traceparent(&value).is_none(), "{value}");
        }
    }

    #[test]
    fn exports_one_child_span_with_fixed_timestamps() {
        use opentelemetry::trace::TracerProvider;
        use opentelemetry_sdk::trace::{InMemorySpanExporter, Sampler, SdkTracerProvider};
        use std::time::{Duration, UNIX_EPOCH};
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_sampler(Sampler::AlwaysOn)
            .with_simple_exporter(exporter.clone())
            .build();
        let tracer = provider.tracer("fixed-time");
        let mut meta = RequestMetaObject::new();
        meta.set_traceparent("00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-00");
        let start = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let end = start + Duration::from_millis(7);
        let span = ToolSpan::start_at(
            &tracer,
            &mut meta,
            "fixed-session",
            "2025-11-25",
            "echo",
            start,
        );
        span.finish_at(&Ok(ServerResult::empty(())), end);
        let spans = exporter.get_finished_spans().unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].start_time, start);
        assert_eq!(spans[0].end_time, end);
        assert_eq!(
            spans[0].parent_span_id,
            SpanId::from_hex("00f067aa0ba902b7").unwrap()
        );
        assert_eq!(
            spans[0].span_context.trace_id(),
            TraceId::from_hex("0af7651916cd43dd8448eb211c80319c").unwrap()
        );
    }

    #[test]
    fn completion_and_cancellation_use_monotonic_duration_from_wall_anchor() {
        use opentelemetry::trace::TracerProvider;
        use opentelemetry_sdk::trace::{InMemorySpanExporter, Sampler, SdkTracerProvider};
        use std::time::{Duration, UNIX_EPOCH};
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_sampler(Sampler::AlwaysOn)
            .with_simple_exporter(exporter.clone())
            .build();
        let tracer = provider.tracer("monotonic-wall-anchor");
        let anchor = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let span = ToolSpan::start_at(
            &tracer,
            &mut RequestMetaObject::new(),
            "session",
            "2025-11-25",
            "echo",
            anchor,
        );
        let monotonic_start = span.monotonic_start;
        let (start, end) = span.finish(&Ok(ServerResult::empty(())));
        assert_eq!(start, anchor);
        let elapsed = end.duration_since(start).unwrap();
        assert!(elapsed <= monotonic_start.elapsed());
        let cancelled = ToolSpan::start_at(
            &tracer,
            &mut RequestMetaObject::new(),
            "session",
            "2025-11-25",
            "cancelled",
            anchor,
        );
        let cancelled_start = cancelled.monotonic_start;
        drop(cancelled);
        let spans = exporter.get_finished_spans().unwrap();
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].start_time, start);
        assert_eq!(spans[0].end_time, end);
        assert_eq!(spans[1].start_time, anchor);
        assert!(spans[1].end_time.duration_since(anchor).unwrap() <= cancelled_start.elapsed());
        assert!(matches!(spans[1].status, Status::Error { .. }));
    }
}

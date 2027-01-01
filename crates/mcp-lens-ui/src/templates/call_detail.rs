use super::layout::{empty, page};
use crate::format::{
    call_status, format_latency_ms, format_micro_cents_to_usd, format_status, format_timestamp_ms,
    pretty_json,
};
use maud::{Html, html};
use mcp_lens_core::{cost::CostEvent, pricing::CostSource};
use mcp_lens_storage_sqlite::SpanRecord;
use std::collections::{HashMap, HashSet};

fn zero_parent(parent: &str) -> bool {
    parent.is_empty() || parent == "0000000000000000"
}

fn traverse(
    root: usize,
    spans: &[SpanRecord],
    children: &HashMap<&str, Vec<usize>>,
    visited: &mut [bool],
    rows: &mut Vec<(usize, usize)>,
) {
    let mut stack = vec![(root, 0_usize)];
    while let Some((index, depth)) = stack.pop() {
        if visited[index] {
            continue;
        }
        visited[index] = true;
        rows.push((index, depth));
        if let Some(children) = children.get(spans[index].span_id.as_str()) {
            for child in children.iter().rev() {
                stack.push((*child, depth.saturating_add(1)));
            }
        }
    }
}

fn hierarchy(spans: &[SpanRecord]) -> Html {
    if spans.is_empty() {
        return empty("No spans recorded for this trace yet");
    }
    let ids: HashSet<_> = spans.iter().map(|span| span.span_id.as_str()).collect();
    let mut children = HashMap::<&str, Vec<usize>>::new();
    let mut roots = Vec::new();
    for (index, span) in spans.iter().enumerate() {
        let parent = span.parent_span_id.as_str();
        if zero_parent(parent) || !ids.contains(parent) {
            roots.push(index);
        } else {
            children.entry(parent).or_default().push(index);
        }
    }
    let mut visited = vec![false; spans.len()];
    let mut rows = Vec::with_capacity(spans.len());
    for root in roots {
        traverse(root, spans, &children, &mut visited, &mut rows);
    }
    for index in 0..spans.len() {
        if !visited[index] {
            traverse(index, spans, &children, &mut visited, &mut rows);
        }
    }
    html! {
        ul class="span-list" {
            @for (index,depth) in rows {
                @let span = &spans[index];
                @let elapsed = u64::try_from(i128::from(span.end_timestamp)-i128::from(span.start_timestamp)).unwrap_or(0);
                li class=(format!("span-card depth-{}",depth.min(8))) data-depth=(depth) {
                    strong { (span.name) } " " span class="muted" { "Depth " (depth) }
                    dl {
                        dt { "Span ID" } dd { (span.span_id) }
                        dt { "Parent span ID" } dd {
                            (span.parent_span_id)
                            @if !zero_parent(&span.parent_span_id) && !ids.contains(span.parent_span_id.as_str()) {
                                " (parent span from external system)"
                            } @else if depth == 0 && !zero_parent(&span.parent_span_id) {
                                " (cycle or disconnected span data)"
                            }
                        }
                        dt { "Started (UTC)" } dd { (format_timestamp_ms(span.start_timestamp)) }
                        dt { "Duration" } dd { (format_latency_ms(elapsed)) }
                        dt { "Status" } dd { (span.status) }
                    }
                    h3 { "Attributes" }
                    pre { (pretty_json(&span.attributes_json)) }
                }
            }
        }
    }
}

pub(crate) fn not_found() -> Html {
    page(
        "Call not found",
        html! { h1 { "Call not found" } p { "This call does not exist or is no longer retained." } a href="/calls" { "Back to calls" } },
    )
}

fn trace_url(trace: &str) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("trace", trace);
    format!("/calls?{}", query.finish())
}

pub(crate) fn render(
    event: &CostEvent,
    spans: &[SpanRecord],
    trace_link: bool,
    task_id: Option<&str>,
) -> Html {
    let pricing = event
        .pricing_model
        .as_ref()
        .and_then(|model| serde_json::to_string_pretty(model).ok())
        .unwrap_or_else(|| "Not applied".into());
    let source = match event.cost_source {
        CostSource::Annotation => "annotation",
        CostSource::PricingModel => "pricing_model",
    };
    page(
        "Call detail",
        html! {
            p class="detail-back" { a class="link-button" href="/calls" { "Back to calls" } }
            h1 { "Call detail" }
            p class="muted" { (event.server_name) " / " (event.tool_name) }
            div class="detail-grid" {
                section class="panel" aria-label="Tool call metadata" {
                    h2 { "Request" }
                    dl {
                        dt { "Tool call ID" } dd { (event.tool_call_id) }
                        dt { "Task ID (client supplied)" } dd { (task_id.unwrap_or("Not supplied")) }
                        dt { "Tenant ID" } dd { (event.tenant_id) }
                        dt { "Trace ID" } dd { (event.trace_id.as_deref().unwrap_or("Not available")) }
                        dt { "Span ID" } dd { (event.span_id.as_deref().unwrap_or("Not available")) }
                        dt { "Timestamp (UTC)" } dd { (format_timestamp_ms(event.timestamp)) " (" (event.timestamp) " ms)" }
                        dt { "Server" } dd { (event.server_name) }
                        dt { "Tool" } dd { (event.tool_name) }
                        dt { "Caller subject" } dd { (event.caller.subject) }
                        dt { "Caller email" } dd { (event.caller.email.as_deref().unwrap_or("Not supplied")) }
                        dt { "Caller role" } dd { (event.caller.role.as_deref().unwrap_or("Not supplied")) }
                    }
                }
                section class="panel" aria-label="Execution details" {
                    h2 { "Execution" }
                    dl {
                        dt { "Pricing model" } dd { pre { (pricing) } }
                        dt { "Cost source" } dd { (source) }
                        dt { "Cost (micro-cents)" } dd { (event.cost_micro_cents) }
                        dt { "Cost (USD)" } dd { (format_micro_cents_to_usd(event.cost_micro_cents)) }
                        dt { "Latency" } dd { (format_latency_ms(event.latency_ms)) " (" (event.latency_ms) " ms)" }
                        dt { "Status" } dd { (Html::from_already_escaped_const(format_status(call_status(event.status)))) }
                    }
                }
            }
            h2 { "Trace hierarchy" }
            @if trace_link {
                @if let Some(trace) = &event.trace_id {
                    p { a class="link-button" href=(trace_url(trace)) { "View all calls in this trace" } }
                }
            }
            (hierarchy(spans))
        },
    )
}

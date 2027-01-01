use super::layout::page;
use crate::{
    format::{
        call_status, format_latency_ms, format_micro_cents_to_usd, format_status,
        format_timestamp_ms,
    },
    routes::CallsParams,
};
use maud::{Html, html};
use mcp_lens_core::cost::CostEvent;

pub(crate) fn call_url(id: &str) -> String {
    const SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    format!(
        "/calls/{}",
        percent_encoding::utf8_percent_encode(id, SEGMENT)
    )
}

pub(crate) fn render(params: &CallsParams, events: &[CostEvent], total: i64) -> Html {
    let filter = &params.filter;
    let status = filter.status.map(call_status).unwrap_or("");
    let shown = i64::try_from(events.len()).unwrap_or(i64::MAX);
    let end = params.offset.saturating_add(shown).min(total);
    page(
        "Calls",
        html! {
            h1 { "Calls" }
            p class="muted" { "Inspect observed MCP tool calls and narrow results with filters." }
            form class="form call-filters" method="get" action="/calls" {
                label { "Server" input name="server" value=(filter.server_name.as_deref().unwrap_or("")); }
                label { "Tool" input name="tool" value=(filter.tool_name.as_deref().unwrap_or("")); }
                label { "Trace ID" input name="trace" value=(params.trace_id.as_deref().unwrap_or("")); }
                label { "Status" select name="status" {
                    @for (value,label) in [("","All"),("ok","ok"),("error","error"),("timeout","timeout")] {
                        option value=(value) selected[status == value] { (label) }
                    }
                } }
                label { "From (epoch ms)" input type="number" name="from" value=(filter.from_timestamp.map(|x| x.to_string()).unwrap_or_default()); }
                label { "To (epoch ms)" input type="number" name="to" value=(filter.to_timestamp.map(|x| x.to_string()).unwrap_or_default()); }
                label { "Per page" input type="number" min="1" max="200" name="per_page" value=(params.per_page); }
                div class="form-actions" {
                    button type="submit" { "Apply filters" }
                    a href="/calls" { "Clear filters" }
                }
            }
            @if events.is_empty() {
                p class="empty" { "No tool calls match these filters. " a href="/calls" { "Clear filters" } }
                p { "Showing 0 of " (total) " calls" }
            } @else {
                p { "Showing " (params.offset + 1) "-" (end) " of " (total) " calls" }
                div class="table-wrap" role="region" aria-label="Tool calls" tabindex="0" {
                    table class="call-table" {
                        caption { "Tool calls matching these filters" }
                        thead { tr { th scope="col" { "Timestamp (UTC)" } th scope="col" { "Server" } th scope="col" { "Tool" } th scope="col" { "Status" } th scope="col" class="num" { "Latency" } th scope="col" class="num" { "Cost (USD)" } th scope="col" { "Detail" } } }
                        tbody {
                            @for event in events {
                                tr {
                                    td class="timestamp" { (format_timestamp_ms(event.timestamp)) }
                                    td { (event.server_name) }
                                    td { (event.tool_name) }
                                    td { (Html::from_already_escaped_const(format_status(call_status(event.status)))) }
                                    td class="num" { (format_latency_ms(event.latency_ms)) }
                                    td class="num" { (format_micro_cents_to_usd(event.cost_micro_cents)) }
                                    td { a href=(call_url(&event.tool_call_id)) { "View call" } }
                                }
                            }
                        }
                    }
                }
            }
            div class="pagination" {
                @if params.page > 1 { a rel="prev" href=(params.page_url(params.page-1)) { "Previous" } }
                span { "Page " (params.page) }
                @if end < total && !events.is_empty() && params.page < i64::MAX {
                    a rel="next" href=(params.page_url(params.page+1)) { "Next" }
                }
            }
        },
    )
}

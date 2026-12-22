use super::layout::{empty, page};
use crate::{
    format::{format_aggregate_micro_cents_to_usd, format_latency_ms, format_timestamp_ms},
    routes::TimeRange,
};
use maud::{Html, html};
use mcp_lens_core::{MetricsSummary, Summary};

pub(crate) fn range_indicator(range: TimeRange) -> Html {
    html! {
        p class="muted" {
            @if range.default { "Last 24 hours: " }
            (format_timestamp_ms(range.from)) " to " (format_timestamp_ms(range.to)) " UTC"
        }
    }
}

pub(crate) fn range_fields(range: TimeRange) -> Html {
    html! {
        label { "From (epoch ms)" input type="number" name="from" value=(range.from); }
        label { "To (epoch ms)" input type="number" name="to" value=(range.to); }
    }
}

fn failure_rate(failures: u64, total: u64) -> String {
    if total == 0 {
        return "0.00%".into();
    }
    let total = u128::from(total);
    let scaled = (u128::from(failures) * 10_000 + total / 2) / total;
    format!("{}.{:02}%", scaled / 100, scaled % 100)
}

pub(crate) fn render(
    range: TimeRange,
    metrics: &MetricsSummary,
    tools: &[(String, String, i128)],
    legacy: &Summary,
) -> Html {
    page(
        "Summary",
        html! {
            h1 { "Summary" }
            (range_indicator(range))
            form class="form" method="get" action="/" {
                (range_fields(range))
                button type="submit" { "Apply range" }
                a href="/" { "Last 24 hours" }
            }
            @if metrics.total_calls == 0 {
                (empty("No tool calls recorded in this time range"))
            } @else {
                div class="cards" {
                    div class="card" { span { "Total calls" } strong { (metrics.total_calls) } }
                    div class="card" { span { "Total cost" } strong { (format_aggregate_micro_cents_to_usd(metrics.total_cost_micro_cents)) } }
                    div class="card" { span { "p95 latency" } strong { (format_latency_ms(metrics.p95_latency_ms)) } }
                    div class="card" { span { "Failures (including timeouts)" } strong { (metrics.failure_count) } }
                    div class="card" { span { "Failure rate" } strong { (failure_rate(metrics.failure_count,metrics.total_calls)) } }
                    div class="card" { span { "Timeouts" } strong { (metrics.timeout_count) } }
                }
                h2 { "Top five tools by cost" }
                div class="table-wrap" {
                    table {
                        thead { tr { th { "Server" } th { "Tool" } th class="num" { "Cost (USD)" } } }
                        tbody {
                            @for (server,tool,cost) in tools {
                                tr { td { (server) } td { (tool) } td class="num" { (format_aggregate_micro_cents_to_usd(*cost)) } }
                            }
                        }
                    }
                }
            }
            (crate::dashboard(legacy))
        },
    )
}

use super::layout::{empty, page};
use crate::{
    charts,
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
    series: &[(i64, i64, i128)],
    bucket_ms: i64,
) -> Html {
    let calls = series
        .iter()
        .map(|&(time, count, _)| (time, count))
        .collect::<Vec<_>>();
    let costs = series
        .iter()
        .map(|&(time, _, cost)| (time, cost))
        .collect::<Vec<_>>();
    let bucket_label = match bucket_ms {
        60_000 => "1-minute",
        300_000 => "5-minute",
        3_600_000 => "1-hour",
        _ => "1-day",
    };
    page(
        "Summary",
        html! {
            h1 { "Summary" }
            (range_indicator(range))
            form class="form" method="get" action="/" {
                (range_fields(range))
                div class="form-actions" {
                    button type="submit" { "Apply range" }
                    a href="/" { "Last 24 hours" }
                }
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
            }
            section aria-label="Usage charts" {
                h2 { "Usage over time" }
                p class="muted" { (bucket_label) " buckets (UTC). Values are totals within each bucket." }
                div class="charts" {
                    section class="chart-card" {
                        h3 { "Calls over time" }
                        (charts::calls_svg(&calls, 560, 224, range.from, range.to, bucket_ms))
                    }
                    section class="chart-card" {
                        h3 { "Cost over time" }
                        (charts::cost_svg(&costs, 560, 224, range.from, range.to, bucket_ms))
                    }
                }
            }
            @if metrics.total_calls > 0 {
                h2 { "Top five tools by cost" }
                div class="table-wrap" tabindex="0" role="region" aria-label="Top five tools by cost" {
                    table {
                        caption { "Tools ranked by total cost in the selected range" }
                        thead { tr { th scope="col" { "Server" } th scope="col" { "Tool" } th scope="col" class="num" { "Cost (USD)" } } }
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

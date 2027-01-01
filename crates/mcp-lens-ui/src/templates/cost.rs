use super::{
    layout::{empty, page},
    summary::{range_fields, range_indicator},
};
use crate::{format::format_aggregate_micro_cents_to_usd, routes::TimeRange};
use maud::{Html, html};
use mcp_lens_storage_sqlite::{CostBreakdown, TaskCostSummary};
use std::collections::BTreeSet;

fn table(
    title: &str,
    label: &str,
    rows: &[(String, i128)],
    total: i128,
    bounded: Option<&CostBreakdown<(String, i128)>>,
) -> Html {
    html! {
        h2 { (title) }
        @if let Some(breakdown) = bounded { (disclosure(breakdown)) }
        @if rows.is_empty() {
            @if bounded.is_some_and(|breakdown| breakdown.matched_groups > 0) {
                (empty("No displayable caller IDs in this time range"))
            } @else {
                (empty("No costs recorded in this time range"))
            }
            p { "Total: " (format_aggregate_micro_cents_to_usd(total)) }
        } @else {
            div class="table-wrap" role="region" aria-label=(title) tabindex="0" {
                table class="cost-table" {
                    caption { (title) " in the selected time range" }
                    thead { tr { th scope="col" { (label) } th scope="col" class="num" { "Cost (USD)" } } }
                    tbody {
                        @for (key,cost) in rows {
                            tr { td { (key) } td class="num" { (format_aggregate_micro_cents_to_usd(*cost)) } }
                        }
                    }
                    tfoot { tr { th scope="row" { "Total" } td class="num" { (format_aggregate_micro_cents_to_usd(total)) } } }
                }
            }
        }
    }
}

fn disclosure<T>(breakdown: &CostBreakdown<T>) -> Html {
    let valid = breakdown
        .matched_groups
        .saturating_sub(breakdown.excluded_invalid_groups);
    let displayed = breakdown.rows.len() as u64;
    let omitted = valid.saturating_sub(displayed);
    html! {
        @if omitted > 0 {
            p class="muted" { "Showing " (displayed) " of " (valid) " valid groups; " (omitted) " not shown." }
        }
        @if breakdown.excluded_invalid_groups > 0 {
            p class="muted" {
                (breakdown.excluded_invalid_groups)
                @if breakdown.excluded_invalid_groups == 1 { " group" } @else { " groups" }
                " with invalid stored identifiers excluded from display."
            }
        }
        @if omitted > 0 || breakdown.excluded_invalid_groups > 0 {
            p class="muted" { "Total includes all matching groups, including those not shown." }
        }
    }
}

pub(crate) fn render(
    range: TimeRange,
    options: &BTreeSet<String>,
    selected: Option<&str>,
    breakdowns: [&[(String, i128)]; 2],
    totals: [i128; 2],
    callers: &CostBreakdown<(String, i128)>,
    tasks: &CostBreakdown<TaskCostSummary>,
) -> Html {
    page(
        "Cost",
        html! {
            h1 { "Cost breakdown" }
            (range_indicator(range))
            form class="form" method="get" action="/cost" {
                (range_fields(range))
                label { "Tool breakdown server" select name="server" {
                    @if options.is_empty() { option value="" { "No servers" } }
                    @for server in options {
                        option value=(server) selected[Some(server.as_str()) == selected] { (server) }
                    }
                } }
                div class="form-actions" {
                    button type="submit" { "Apply filters" }
                    a href="/cost" { "Last 24 hours" }
                }
            }
            div class="cost-grid" {
                section { (table("By server","Server",breakdowns[0],totals[0],None)) }
                section {
                    (table("By tool","Tool",breakdowns[1],totals[1],None))
                    @if let Some(server) = selected { p class="muted" { "Tools for server: " (server) } }
                }
                section {
                    (table("By caller", "Caller", &callers.rows, callers.total_cost_micro_cents, Some(callers)))
                }
                section {
                    h2 { "By task" }
                    p class="muted" { "Client-supplied IDs grouped by caller. Observed calls in the selected range only; missing IDs are excluded. Completion is not inferred." }
                    (disclosure(tasks))
                    @if tasks.rows.is_empty() {
                        @if tasks.matched_groups == 0 { (empty("No task IDs recorded in this time range")) }
                        @else {
                            (empty("No displayable task IDs in this time range"))
                            p { "Total: " (format_aggregate_micro_cents_to_usd(tasks.total_cost_micro_cents)) }
                        }
                    } @else {
                        div class="table-wrap" role="region" aria-label="By task" tabindex="0" {
                            table class="cost-table task-table" {
                                caption { "Observed task costs in the selected time range" }
                                thead { tr { th scope="col" { "Caller" } th scope="col" { "Task ID" } th scope="col" class="num" { "Calls" } th scope="col" class="num" { "Cost (USD)" } } }
                                tbody {
                                    @for task in &tasks.rows {
                                        tr { td { (task.caller_subject) } td { (task.task_id) } td class="num" { (task.calls) } td class="num" { (format_aggregate_micro_cents_to_usd(task.cost_micro_cents)) } }
                                    }
                                }
                                tfoot { tr { th scope="row" colspan="3" { "Total" } td class="num" { (format_aggregate_micro_cents_to_usd(tasks.total_cost_micro_cents)) } } }
                            }
                        }
                    }
                }
            }
        },
    )
}

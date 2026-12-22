use super::layout::{empty, page};
use crate::format::pretty_json;
use maud::{Markup, html};
use mcp_lens_storage_sqlite::ServerConfig;

pub(crate) fn render(servers: &[ServerConfig]) -> Markup {
    page(
        "Servers",
        html! {
            h1 { "Servers" }
            @if servers.is_empty() {
                (empty("No servers configured"))
            } @else {
                div class="table-wrap" {
                    table {
                        thead { tr { th { "Server" } th { "Transport" } th { "Configuration" } th { "Enabled" } th { "Default pricing model reference" } } }
                        tbody {
                            @for server in servers {
                                tr {
                                    td { (server.name) }
                                    td { (server.transport) }
                                    td {
                                        @if server.transport == "stdio" {
                                            "Command: " (server.command.as_deref().unwrap_or("Not configured"))
                                            @if let Some(args) = &server.args_json { pre { (pretty_json(args)) } }
                                        } @else if server.transport == "http" {
                                            "URL: " (server.url.as_deref().unwrap_or("Not configured"))
                                        }
                                    }
                                    td {
                                        @if server.enabled { span class="badge ok" { "enabled" } }
                                        @else { span class="badge neutral" { "disabled" } }
                                    }
                                    td { (server.pricing_model_id.as_deref().unwrap_or("None")) }
                                }
                            }
                        }
                    }
                }
            }
            footer { "This page reflects configuration only. Enabled means configuration-level enabled; live connection state is not tracked." }
        },
    )
}

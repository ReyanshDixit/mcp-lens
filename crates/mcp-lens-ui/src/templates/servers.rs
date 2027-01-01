use super::layout::{empty, page};
use crate::format::pretty_json;
use maud::{Html, html};
use mcp_lens_storage_sqlite::ServerConfig;

pub(crate) fn render(servers: &[ServerConfig]) -> Html {
    page(
        "Servers",
        html! {
            h1 { "Servers" }
            p class="muted" { "This page reflects configuration only. Enabled means configuration-level enabled; live connection state is not tracked." }
            @if servers.is_empty() {
                (empty("No servers configured"))
            } @else {
                div class="table-wrap" role="region" aria-label="Server configuration" tabindex="0" {
                    table class="server-table" {
                        caption { "Configured downstream MCP servers" }
                        thead { tr { th scope="col" { "Server" } th scope="col" { "Transport" } th scope="col" { "Configuration" } th scope="col" { "Enabled" } th scope="col" { "Default pricing model reference" } } }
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
        },
    )
}

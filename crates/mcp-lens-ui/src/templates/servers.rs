use super::layout::{empty, page};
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
                            @for raw_server in servers {
                                @let server = raw_server.redacted_metadata();
                                tr {
                                    td { (server.name) }
                                    td { (server.transport) }
                                    td {
                                        @if server.transport == "stdio" {
                                            "Command: " (if server.command.is_some() { "Configured (value hidden)" } else { "Not configured" })
                                            @if let Some(args) = &server.args_json {
                                                @if let Ok(values) = serde_json::from_str::<Vec<String>>(args) {
                                                    p { "Arguments: " (values.len()) " (values hidden)" }
                                                }
                                            }
                                        } @else if server.transport == "http" {
                                            "URL origin: " (server.url.as_deref().unwrap_or("Not configured"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_server_metadata_never_reaches_rendered_html() {
        let raw = [
            ServerConfig {
                name: "<historical-stdio>".into(),
                transport: "stdio".into(),
                command: Some("synthetic-command".into()),
                args_json: Some(r#"["synthetic-argument"]"#.into()),
                url: None,
                pricing_model_id: None,
                enabled: false,
            },
            ServerConfig {
                name: "historical-http".into(),
                transport: "http".into(),
                command: None,
                args_json: None,
                url: Some("https://synthetic-user:synthetic-password@example.test/synthetic-path?token=synthetic-query#synthetic-fragment".into()),
                pricing_model_id: Some("legacy-ref".into()),
                enabled: false,
            },
        ];
        let html = render(&raw).into_string();
        assert!(html.contains("&lt;historical-stdio&gt;"));
        assert!(html.contains("Configured (value hidden)"));
        assert!(html.contains("Arguments: 1 (values hidden)"));
        assert!(html.contains("https://example.test"));
        assert!(html.contains("legacy-ref"));
        assert!(!html.contains("synthetic-"));
    }
}

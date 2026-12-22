use maud::{DOCTYPE, Markup, html};
use mcp_lens_core::Summary;

pub fn dashboard(summary: &Summary) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "mcp-lens" }
            }
            body {
                main {
                    h1 { "mcp-lens" }
                    h2 { "MCP HTTP request summary" }
                    dl {
                        dt { "Requests" } dd { (summary.requests) }
                        dt { "HTTP errors" } dd { (summary.http_errors) }
                        dt { "Requests with attributed cost" } dd { (summary.attributed_requests) }
                        dt { "Attributed cost (micro-USD)" } dd { (summary.cost_microusd) }
                    }
                    p { "Counts describe HTTP requests, not individual tool calls. Unpriced requests are excluded from attributed cost." }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_summary() {
        let page = dashboard(&Summary {
            requests: 7,
            ..Summary::default()
        })
        .into_string();
        assert!(page.contains("<dd>7</dd>"));
        assert!(page.contains("Unpriced requests"));
    }
}

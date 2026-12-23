pub mod charts;
mod format;
mod routes;
mod templates;

use axum::{Router, routing::get};
use maud::{Html, html};
use mcp_lens_core::Summary;
use mcp_lens_storage_sqlite::SqliteStore;
use std::sync::Arc;

#[derive(Clone)]
pub struct UiState {
    pub store: Arc<SqliteStore>,
}

pub fn router(state: UiState) -> Router {
    Router::new()
        .route("/", get(routes::summary))
        .route("/calls", get(routes::calls))
        .route("/calls/{tool_call_id}", get(routes::call_detail))
        .route("/servers", get(routes::servers))
        .route("/cost", get(routes::cost))
        .with_state(state)
}

fn dashboard(summary: &Summary) -> Html {
    html! {
        details {
            summary { "Legacy HTTP request summary (all time)" }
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

#[cfg(test)]
mod route_tests;

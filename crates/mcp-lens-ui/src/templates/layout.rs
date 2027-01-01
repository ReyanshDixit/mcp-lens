use maud::{DOCTYPE, Html, html};

const INTER_CSS: &str = include_str!("fonts/inter.css");
const CSS: &str = include_str!("dashboard.css");

pub(crate) fn page(title: &str, body: Html) -> Html {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) " | mcp-lens" }
                style { (Html::from_already_escaped_const(INTER_CSS)) (Html::from_already_escaped_const(CSS)) }
            }
            body {
                a class="skip-link" href="#content" { "Skip to content" }
                header {
                    div class="header-inner" {
                        a class="brand" href="/" { span class="brand-mark" aria-hidden="true" {} "mcp-lens" }
                        nav aria-label="Dashboard" {
                            a href="/" aria-current=[(title == "Summary").then_some("page")] { "Summary" }
                            a href="/calls" aria-current=[matches!(title, "Calls" | "Call detail" | "Call not found").then_some("page")] { "Calls" }
                            a href="/servers" aria-current=[(title == "Servers").then_some("page")] { "Servers" }
                            a href="/cost" aria-current=[(title == "Cost").then_some("page")] { "Cost" }
                        }
                    }
                }
                main id="content" {
                    (body)
                    footer { "All timestamps are UTC. Tenant: default. Cost data is observational." }
                }
            }
        }
    }
}

pub(crate) fn empty(message: &str) -> Html {
    html! { p class="empty" { (message) } }
}

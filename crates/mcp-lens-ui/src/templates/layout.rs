use maud::{DOCTYPE, Html, html};

const DM_SANS_CSS: &str = include_str!("fonts/dm-sans.css");

const CSS: &str = r#"
:root {
    color-scheme: light;
    --ink: #0a0a0a;
    --muted: #525252;
    --line: #d6d6d6;
    --surface: #ffffff;
    --subtle: #f5f5f5;
    --control: #767676;
}
* { box-sizing: border-box; }
body {
    margin: 0;
    background: #ffffff;
    color: #0a0a0a;
    font-family: "DM Sans", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
    font-size: 15px;
    line-height: 1.6;
}
header { background: var(--surface); border-bottom: 1px solid var(--line); }
.header-inner {
    max-width: 1200px;
    margin: 0 auto;
    padding: 16px 24px;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 16px 32px;
}
.brand { color: var(--ink); font-size: 20px; font-weight: 700; letter-spacing: -.03em; text-decoration: none; }
nav { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 24px; }
nav a { color: var(--muted); text-decoration: none; padding: 8px 0; }
nav a[aria-current="page"] { color: var(--ink); font-weight: 700; text-decoration: underline; text-underline-offset: 8px; }
nav a:hover { color: var(--ink); text-decoration: underline; text-underline-offset: 8px; }
main { max-width: 1200px; min-width: 0; margin: 0 auto; padding: 32px 24px 48px; }
h1 { font-size: 32px; font-weight: 700; line-height: 1.25; margin: 0 0 8px; letter-spacing: -.035em; }
h2 { font-size: 20px; line-height: 1.4; font-weight: 700; margin: 32px 0 16px; letter-spacing: -.015em; }
h3 { font-size: 16px; font-weight: 700; margin: 16px 0 8px; }
p { margin: 8px 0 16px; }
a { color: var(--ink); text-decoration: underline; text-underline-offset: 3px; }
a:hover { text-decoration-thickness: 2px; }
:focus-visible { outline: 2px solid var(--ink); outline-offset: 3px; }
.muted, footer { color: var(--muted); }
.cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(160px, 100%), 1fr)); gap: 16px; margin: 24px 0; }
.card, .panel, details, .chart-card { min-width: 0; background: var(--surface); border: 1px solid var(--line); border-radius: 8px; padding: 16px; }
.card span { display: block; color: var(--muted); font-size: 14px; }
.card strong { display: block; font-size: 24px; line-height: 1.3; font-weight: 700; margin-top: 8px; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; }
.charts { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(360px, 100%), 1fr)); gap: 16px; margin: 24px 0; align-items: start; }
.chart-card h2, .chart-card h3 { margin: 0 0 16px; }
.chart { display: block; width: 100%; height: auto; max-width: 100%; font-variant-numeric: tabular-nums; }
.chart text { font-family: inherit; }
.form { display: flex; flex-wrap: wrap; align-items: end; gap: 16px; margin: 24px 0; padding: 16px; border: 1px solid var(--line); border-radius: 8px; }
label { display: flex; flex: 1 1 144px; min-width: 0; flex-direction: column; gap: 8px; color: var(--muted); font-size: 14px; }
input, select, button {
    font: inherit;
    padding: 8px;
    min-height: 40px;
    border: 1px solid var(--control);
    border-radius: 8px;
    background: var(--surface);
    color: var(--ink);
    min-width: 0;
    max-width: 100%;
}
input[type=number] { font-variant-numeric: tabular-nums; }
button { background: var(--ink); color: var(--surface); border-color: var(--ink); font-weight: 700; padding-inline: 16px; cursor: pointer; }
button:hover { background: #303030; }
.form > a { align-self: center; }
.table-wrap { max-width: 100%; overflow-x: auto; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); }
table { width: 100%; min-width: 100%; border-collapse: collapse; text-align: left; }
caption { text-align: left; color: var(--muted); font-size: 14px; font-weight: 400; padding: 16px; border-bottom: 1px solid var(--line); }
th, td { padding: 16px; border-bottom: 1px solid var(--line); vertical-align: top; overflow-wrap: anywhere; }
thead th { background: var(--subtle); font-size: 13px; color: var(--muted); font-weight: 700; white-space: nowrap; }
tbody tr:last-child > * { border-bottom: 0; }
tfoot { font-weight: 700; background: var(--subtle); border-top: 1px solid var(--line); }
tfoot tr:last-child > * { border-bottom: 0; }
.num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
.timestamp { font-variant-numeric: tabular-nums; white-space: nowrap; }
.badge { display: inline-block; padding: 0 8px; min-height: 24px; border-radius: 16px; font-weight: 700; font-size: 13px; line-height: 24px; white-space: nowrap; }
.ok { background: #0a7c3e; color: #ffffff; }
.error { background: #c0392b; color: #ffffff; }
.timeout { background: #b8860b; color: #0a0a0a; }
.neutral { background: var(--subtle); color: var(--muted); }
.pagination { display: flex; flex-wrap: wrap; gap: 16px; align-items: center; margin-top: 16px; font-variant-numeric: tabular-nums; }
.pagination a { padding: 8px 16px; border: 1px solid var(--control); border-radius: 8px; text-decoration: none; }
.pagination a:hover { text-decoration: underline; }
.empty { padding: 24px; border: 1px dashed var(--control); border-radius: 8px; background: var(--surface); }
dl { display: grid; grid-template-columns: minmax(128px, 1fr) minmax(0, 3fr); gap: 8px 16px; margin: 0; }
dt { color: var(--muted); }
dd { min-width: 0; margin: 0; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; }
details { margin-top: 24px; }
details summary { cursor: pointer; font-weight: 700; }
details dl { margin-top: 16px; }
pre { white-space: pre-wrap; overflow-wrap: anywhere; background: var(--subtle); padding: 8px; border-radius: 8px; margin: 8px 0; }
.span-list { margin: 16px 0; padding: 0; list-style: none; }
.span-card { min-width: 0; border-left: 2px solid var(--control); margin: 16px 0; padding: 8px 16px; }
.span-card dl { margin-top: 8px; }
.depth-1 { margin-left: 8px; } .depth-2 { margin-left: 16px; } .depth-3 { margin-left: 24px; }
.depth-4 { margin-left: 32px; } .depth-5 { margin-left: 40px; } .depth-6 { margin-left: 48px; }
.depth-7 { margin-left: 56px; } .depth-8 { margin-left: 64px; }
footer { border-top: 1px solid var(--line); margin-top: 32px; padding-top: 16px; font-size: 13px; }
@media (max-width: 600px) {
    .header-inner { padding: 16px; gap: 8px 24px; }
    nav { gap: 8px 16px; }
    main { padding: 24px 16px 32px; }
    h1 { font-size: 28px; }
    .form { gap: 8px; }
    .form label { flex-basis: 100%; }
    dl { grid-template-columns: 1fr; gap: 8px; }
    dd { margin-bottom: 8px; }
    .span-card { margin-left: 0; padding: 8px; }
    th, td { padding: 8px 16px; }
}
"#;

pub(crate) fn page(title: &str, body: Html) -> Html {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) " | mcp-lens" }
                style { (Html::from_already_escaped_const(DM_SANS_CSS)) (Html::from_already_escaped_const(CSS)) }
            }
            body {
                header {
                    div class="header-inner" {
                        a class="brand" href="/" { "mcp-lens" }
                        nav aria-label="Dashboard" {
                            a href="/" aria-current=[(title == "Summary").then_some("page")] { "Summary" }
                            a href="/calls" aria-current=[matches!(title, "Calls" | "Call detail" | "Call not found").then_some("page")] { "Calls" }
                            a href="/servers" aria-current=[(title == "Servers").then_some("page")] { "Servers" }
                            a href="/cost" aria-current=[(title == "Cost").then_some("page")] { "Cost" }
                        }
                    }
                }
                main {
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

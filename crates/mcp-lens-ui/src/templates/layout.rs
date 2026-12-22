use maud::{DOCTYPE, Html, html};

const CSS: &str = r#"
:root { color-scheme: light; --ink: #17212d; --muted: #546575; --line: #dce4ea; --surface: #fff; --accent: #144f78; }
* { box-sizing: border-box; }
body { margin: 0; background: #f4f7fa; font: 15px/1.55 system-ui, sans-serif; color: var(--ink); }
header { background: #142637; color: #fff; padding: 1rem max(1rem, calc((100vw - 1180px)/2)); }
header a { color: #e9f5ff; text-decoration: none; }
.brand { display: block; font-size: 1.25rem; font-weight: 700; letter-spacing: -.02em; }
nav { display: flex; flex-wrap: wrap; gap: 1rem; margin-top: .7rem; }
nav a:hover, nav a:focus-visible { text-decoration: underline; }
main { max-width: 1180px; margin: 0 auto; padding: 1.5rem 1rem 3rem; }
h1 { font-size: 1.85rem; line-height: 1.2; margin: .4rem 0; letter-spacing: -.03em; }
h2 { font-size: 1.2rem; margin: 1.5rem 0 .6rem; }
a { color: var(--accent); }
.muted, footer { color: var(--muted); }
.cards { display: grid; grid-template-columns: repeat(auto-fit,minmax(165px,1fr)); gap: .8rem; margin: 1rem 0; }
.card, .panel, details { background: var(--surface); border: 1px solid var(--line); border-radius: 8px; padding: 1rem; }
.card span { display: block; color: var(--muted); font-size: .9rem; }
.card strong { display: block; font-size: 1.45rem; margin-top: .25rem; font-variant-numeric: tabular-nums; }
.form { display: flex; flex-wrap: wrap; align-items: end; gap: .7rem; margin: .8rem 0; }
label { display: flex; flex-direction: column; gap: .25rem; color: var(--muted); font-size: .86rem; }
input, select, button { font: inherit; padding: .42rem .55rem; border: 1px solid #a9bac7; border-radius: 5px; background: white; color: var(--ink); min-width: 0; }
input[type=number] { width: 10rem; }
button { background: #144f78; color: white; border-color: #144f78; cursor: pointer; }
.table-wrap { overflow-x: auto; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); }
table { width: 100%; border-collapse: collapse; text-align: left; }
th, td { padding: .65rem .8rem; border-bottom: 1px solid var(--line); vertical-align: top; overflow-wrap: anywhere; }
th { background: #e9eff4; font-size: .83rem; color: #344c61; }
tr:last-child td { border-bottom: 0; }
tfoot { font-weight: 700; background: #edf3f7; }
.num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
.badge { display: inline-block; padding: .15rem .5rem; border-radius: 999px; font-weight: 600; font-size: .8rem; }
.ok { background: #dcf3e5; color: #17582e; }
.error { background: #fce2e1; color: #8b2424; }
.timeout { background: #fff0c4; color: #765100; }
.neutral { background: #edf0f2; color: #4b5965; }
.pagination { display: flex; flex-wrap: wrap; gap: 1rem; align-items: center; margin-top: .8rem; }
.empty { padding: 1rem; border: 1px dashed #b8c7d2; border-radius: 8px; background: var(--surface); }
dl { display: grid; grid-template-columns: minmax(7rem, 1fr) minmax(0, 3fr); gap: .35rem 1rem; }
dt { color: var(--muted); } dd { margin: 0; overflow-wrap: anywhere; }
pre { white-space: pre-wrap; overflow-wrap: anywhere; background: #eef3f7; padding: .6rem; border-radius: 5px; margin: .4rem 0; }
.span-list { padding: 0; list-style: none; }
.span-card { border-left: 3px solid #9dbbd1; margin: .7rem 0; padding: .8rem; background: var(--surface); }
.depth-1 { margin-left: 1rem; } .depth-2 { margin-left: 2rem; } .depth-3 { margin-left: 3rem; }
.depth-4 { margin-left: 4rem; } .depth-5 { margin-left: 5rem; } .depth-6 { margin-left: 6rem; }
.depth-7 { margin-left: 7rem; } .depth-8 { margin-left: 8rem; }
footer { margin-top: 2rem; font-size: .85rem; }
@media (max-width: 600px) { dl { grid-template-columns: 1fr; } .span-card { margin-left: .3rem; } }
"#;

pub(crate) fn page(title: &str, body: Html) -> Html {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) " | mcp-lens" }
                style { (Html::from_already_escaped_const(CSS)) }
            }
            body {
                header {
                    a class="brand" href="/" { "mcp-lens" }
                    nav aria-label="Dashboard" {
                        a href="/" { "Summary" }
                        a href="/calls" { "Calls" }
                        a href="/servers" { "Servers" }
                        a href="/cost" { "Cost" }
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

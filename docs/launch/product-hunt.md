# Product Hunt launch fields and maker comment

**[HUMAN ACTION REQUIRED]** Publish only after the stable release,
artifact checksums, container smoke tests, installation walkthrough and
synthetic demo are verified. Use your own maker account. No launch is
scheduled or submitted.

## Listing fields (copy individually)

**Name:** mcp-lens

**Tagline:** Self-hosted observability and cost attribution for MCP

**Description:**

A self-hosted Rust gateway for MCP tool calls. Route stdio and HTTP servers, correlate OpenTelemetry spans with cost events, and inspect latency, errors and attributed costs in SQLite and a local dashboard. Apache-2.0; auth and TLS at ingress.

**URL:** https://github.com/ReyanshDixit/mcp-lens

**Topics:** Developer Tools, Open Source, Artificial Intelligence. Choose
the closest current options. **Pricing:** Free open source; deployment
and downstream provider charges are the operator's responsibility.

## First maker comment (draft; review, personalize and disclose)

Product Hunt's [commenting guidelines](https://help.producthunt.com/en/articles/10030102-commenting-guidelines)
discourage generated comments. Its more recent [Likely AI comment FAQ](https://help.producthunt.com/en/articles/16631218-what-is-a-likely-ai-comment)
states AI-written comments are allowed but human contributions are
preferable. Use your own voice, only true personal experience, and
retain the AI-assistance disclosure if using this draft. If current
rules forbid generated maker comments, write yours independently
instead. Do not paste a fabricated incident.

I maintain mcp-lens, and I wanted a way to inspect individual MCP calls instead of guessing from an agent-level total. For example, our synthetic local demo models a $41 attributed total across 14 calls to three tool servers. This is a configured pricing exercise, not a customer bill or an actual paid model session.

General APM can record requests and latency, but it does not automatically understand MCP session routing, tool names, downstream cost annotations or the difference between measured and estimated cost. The aim here is not to replace APM; it is to make this protocol boundary easier to inspect.

mcp-lens is an Apache-2.0 Rust gateway. It links admitted tool calls to OpenTelemetry trace context and SQLite cost observations, keeps the dashboard on the same listener, and exports metrics. The local demo can run without a cloud account. Auth and TLS still belong at ingress, and the gateway cannot see private LLM usage inside a downstream implementation.

I would particularly like to hear which real transport, pricing annotation or operational integration you need. Reproducible compatibility reports are more useful than rankings. This launch description was drafted with AI assistance from the project source and reviewed by the maker before publication.

## Gallery: five genuine captures

**[HUMAN ACTION REQUIRED]** Capture the released build, with synthetic
data clearly labeled in each image. Use the [demo script](demo-video-script.md)
and verified demo evidence. Product Hunt [media guidance](https://help.producthunt.com/en/articles/17834537-4-build-your-product-page)
recommends 1270 x 760 images; use letterbox/padding, not a distorted
screenshot or misleading simulated interface. Existing historical
synthetic screenshots are in [docs/screenshots](../screenshots/README.md);
recapture from the released build. No actual customer data, secrets,
private trace attributes or other products' logos.

| Shot | Exact screen and crop | Alt text |
| --- | --- | --- |
| 1 | Summary dashboard, all metric cards and both SVG charts visible; select demo time window with all 14 calls and label "synthetic rates" | Summary dashboard with 14 synthetic calls, aggregate attributed cost, latency and call and cost charts. |
| 2 | Calls table filtered to the highest-cost route; preserve server, tool, status and cost headers, with no actual user identity | Calls dashboard filtered to the summarize server, showing the synthetic tool call and its attributed cost. |
| 3 | Selected call detail with visible call ID, trace hierarchy and external parent note if present; crop sensitive values | Call detail showing a sampled tool span, trace and span identifiers, pricing source and duration. |
| 4 | Cost page with all three server totals for the selected demo window; server, tool and caller views visible where viewport allows | Cost attribution by server for three configured synthetic fixed rates, not provider billing. |
| 5 | Servers page with three stdio fixture routes and enabled state; keep the title and footer noting configuration-only status | Server registry showing lookup, extract and summarize local demo routes. |

Create a simple square project mark at 240 x 240 pixels (up to 2 MB)
if needed. No claim that a custom logo or gallery has been uploaded.

## Launch day and engagement

Suggested Tuesday/Wednesday/Thursday, 12:01 AM Pacific (1:31 PM IST
during PST; 12:31 PM IST during PDT). Verify the actual scheduling
window in the maker dashboard. Allow two hours for first responses and
check again later. Do not use all-day standby if you cannot be present.

[Promotion rules](https://help.producthunt.com/en/articles/17734384-5-how-to-promote-your-launch-and-what-to-avoid):
do not ask for upvotes, do not buy votes, one original maker launch
comment per person from their real account; genuine follow-up replies
are welcome. No reciprocal voting, engagement pods, paid comments,
mass mentions, unsolicited DMs or automatic replies. Invite product
testing and constructive feedback, not ranking manipulation.

# Product Hunt launch package

[HUMAN ACTION REQUIRED] Save as a draft until the stable v1.0.0 release exists, release checksums and both container architectures have been verified, and the first-time install and demo have been repeated against the released artifacts. No launch has been scheduled or posted.

## Listing fields

Name: mcp-lens

Tagline: Self-hosted observability and cost attribution for MCP

Description:

See which MCP tools were called, how long they took, whether they failed, and what cost can be attributed. mcp-lens routes Streamable HTTP sessions to stdio or HTTP servers, correlates OpenTelemetry spans with cost events, and retains them locally in SQLite. A built-in dashboard and Prometheus metrics help operators investigate tool usage. Open source, Apache-2.0. Costs require trusted annotations or configured pricing; authentication and TLS belong at ingress.

Primary link: https://github.com/ReyanshDixit/mcp-lens

Pricing: Free, open source; operators pay for their own infrastructure and downstream services.

Topics: Developer Tools, Open Source, Artificial Intelligence (select the matching available topics in the form, no more than three).

Role: Maker (personal account; identify actual contributors only).

## First maker comment: human-authored outline

Product Hunt explicitly discourages AI-generated comments. Write this in your own words rather than pasting generated text, and answer only with real experience. Use these prompts to structure the pinned maker comment:

- Introduce yourself and your actual role in building mcp-lens.
- Describe the genuine debugging or cost question that motivated the tool. If this started as a learning project, say so openly.
- Explain what is shipped: session-aware routing, correlated spans/costs, SQLite, and dashboard.
- Explain what is not shipped: visibility into hidden LLM requests, automatic token discovery, and built-in authentication/TLS.
- Ask a specific question: which transport, cost annotation or operational integration would operators actually need?
- Link the repository and released install instructions. Invite feedback or reproducible compatibility reports, not votes.

Do not generate comments or replies with AI. Make each response a real conversation.

## Gallery plan

The official recommended image size is 1270 × 760 pixels; square logo, 240 × 240 pixels (up to 2 MB). Recapture against released build or adapt these real synthetic fixture captures without distorting aspect ratio. Use letterbox/padding if needed, not cropped labels. Do not include private data or fabricate screenshots.

1. Summary: `docs/screenshots/after-summary.png` — call volume, costs, latency and trends.
2. Calls list: `docs/screenshots/after-calls.png` — filter by server, tool and status.
3. Call detail: `docs/screenshots/after-call-detail.png` — invocation details and trace hierarchy.
4. Cost: `docs/screenshots/after-cost.png` — breakdown by server, tool and caller.
5. Server registry: `docs/screenshots/after-servers.png` — configured downstream servers.

Label gallery contents as synthetic data. For the logo, create a clean square product mark without emoji or other products' trademarks. Logo is not yet supplied. Optional demo: 60–90 seconds recording an actual released gateway startup, MCP tool call, calls page and metrics. Explain the annotation blind spot aloud.

## Launch window

Choose the first Tuesday or Wednesday after stable artifact verification, documentation review and an available maker support day; avoid major holidays and exam commitments. This is a practical recommendation, not a ranking guarantee. Product Hunt launches at 00:01 Pacific on the selected day. That corresponds to 13:31 India time during Pacific standard time, and 12:31 India time during daylight saving time. Be available for the first hours and follow up the next day. Schedule only once everything is ready, within the platform's available 30-day window.

Share the link only where relevant and welcomed, and request feedback rather than upvotes. No mass outreach, incentives, fake accounts or bots. Success means meaningful operator feedback, reproducible installs and actionable issues, not leaderboard manipulation.

## Official guidance

- [Submission fields and media](https://help.producthunt.com/en/articles/17834537-4-build-your-product-page)
- [Launch timing](https://help.producthunt.com/en/articles/17734355-3-set-your-goals-and-pick-your-launch-date)
- [Promotion rules](https://help.producthunt.com/en/articles/17734384-5-how-to-promote-your-launch-and-what-to-avoid)
- [Commenting rules](https://help.producthunt.com/en/articles/10030102-commenting-guidelines)
- [Unreleased products](https://help.producthunt.com/en/articles/484932-can-i-submit-an-unreleased-product)

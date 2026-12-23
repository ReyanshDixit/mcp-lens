# Ahead of AI

## Operator header (do not paste)

- Route: **VERIFY BEFORE SENDING.** [Ahead of AI's About page](https://magazine.sebastianraschka.com/about) links to [Sebastian Raschka's contact page](https://sebastianraschka.com/contact/), which publishes general/business correspondence routes, not a newsletter-submission channel. The author notes limited email and DM capacity. Use only an explicit relevant editorial invitation or confirmed story-tip route; otherwise skip.
- Best time: Tuesday–Thursday during confirmed recipient working hours. No verified best time; do not infer the recipient's location.
- Research angle only, not general promotion. Human approval and current source verification needed. No false release, customer, incident or experimental results. No unsolicited pitch to personal/business address.

## Paste-ready draft

Subject: Research angle: what can MCP observability actually measure?

Hi Sebastian, I'm Reyansh, the maintainer of mcp-lens. Imagine a hypothetical agent experiment that attributes $41 to 14 calls across 3 MCP servers. This is not an actual experiment or observed bill. The interesting measurement problem is which costs can be accounted for at the tool boundary and which require instrumentation within the tool.

mcp-lens explores that distinction as a self-hosted Rust gateway. It correlates per-call OpenTelemetry traces, latency and outcomes with SQLite cost events; actual token costs require downstream annotations, whereas fixed or duration-based estimates depend on the configured assumptions. An MCP observer cannot independently establish hidden model usage.

The Apache-2.0 source and local setup are at https://github.com/ReyanshDixit/mcp-lens; a stable release is still in preparation. Would you consider covering this measurement boundary in a future discussion of reproducible agent experiments?

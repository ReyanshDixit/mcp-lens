# Latent Space

## Operator header (do not paste)

- **Route:** `tips@latent.space`, the published editorial tips address. [Official About page](https://latent.space/about/).
- **Policy and fit:** The publication covers technical AI engineering work and welcomes story tips at that address. Submit one relevant, personalized tip, not a sponsorship inquiry or repeated promotion. Coverage remains an editorial decision.
- **Suggested time:** Tuesday or Wednesday, 9–11 a.m. US Eastern (7:30–9:30 p.m. IST in winter). Practical editorial-hours suggestion, not a published rule or measured optimum.
- **Gate:** Send only after human approval and an up-to-date check of the public source, quick-start instructions and known limitations. Do not claim a v1.0.0 release until the release gates are complete and the tag is published. No attachment is required.

## Paste-ready pitch

Subject: Story tip: tracing and attributing cost at the MCP boundary

Hi Latent Space team, I'm Reyansh, the maintainer of mcp-lens, an Apache-2.0 project for observing agent-to-tool interactions at the Model Context Protocol boundary. The engineering question behind it is how to connect a tool call's trace, latency, failure outcome and cost when several downstream servers sit behind the same gateway.

The gateway is a single Rust binary with Streamable HTTP ingress, isolated stdio or HTTP downstream sessions, W3C trace propagation, OpenTelemetry spans, SQLite storage and a local dashboard. Cost attribution uses downstream annotations or explicit pricing configuration; it cannot see LLM calls made inside a tool.

The source and reproducible local quick start are here: https://github.com/ReyanshDixit/mcp-lens. The project is preparing its first stable release. If the protocol-level observability and cost-accounting tradeoffs are relevant to your coverage, I'd welcome your feedback or consideration as a technical story tip.

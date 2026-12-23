# Latent Space

## Operator header (do not paste)

- Route: `tips@latent.space`, explicitly listed for stories and tips on the [official About page](https://latent.space/about/). This is an editorial tip, not a sponsorship inquiry.
- Best time: Tuesday or Wednesday, 9–11 a.m. US Eastern (7:30–9:30 p.m. IST in winter). Suggested editorial-hours window, not an officially stated preference.
- Send once, manually, only after approval and a public source/quick-start check. The example figures are hypothetical. The stable release is still in preparation; do not change that wording without verifying publication.

## Paste-ready draft

Subject: Story tip: the missing telemetry boundary between agents and MCP tools

Hi Latent Space team, I'm Reyansh, the maintainer of mcp-lens. Imagine an agent run attributed $41 in cost across 14 tool calls to 3 MCP servers. This is an illustrative scenario, not a real incident or measured result. The engineering question is whether we can trace that cost back to individual invocations, alongside their latency and failures.

I built mcp-lens to explore that boundary: a self-hosted Apache-2.0 Rust gateway that correlates MCP calls, OpenTelemetry spans and SQLite cost events across stdio and HTTP servers. Costs are annotated by downstream servers or calculated from configured pricing. It cannot inspect hidden LLM calls inside tools, and the accounting is best-effort rather than a billing ledger.

The source and local quick start are at https://github.com/ReyanshDixit/mcp-lens, with the stable release still in preparation. Would you consider this as a technical story about what MCP-layer telemetry can, and cannot, establish?

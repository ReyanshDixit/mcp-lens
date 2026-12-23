# TLDR AI

## Operator header (do not paste)

- Route: **VERIFY BEFORE SENDING.** No current editorial inbox or submission form was verified on the [official newsletter page](https://tldr.tech/ai), [archive](https://tldr.tech/ai/archives) or [recent issue](https://tldr.tech/ai/2026-12-22). If a current reader issue explicitly invites tips, verify its reply route. Do not guess an address or use the customer-support/privacy inbox.
- Best time: Monday–Thursday, 9–11 a.m. US Eastern (7:30–9:30 p.m. IST in winter) after route confirmation. Publication runs weekdays, but pitch timing is a suggestion.
- Hold until human approval and verified contact. Do not repurpose as a community submission where original human-written content is required. No cold blast, fake release, usage or benchmark claims.

## Paste-ready draft

Subject: Engineering story tip: observing cost across MCP server calls

Hi TLDR AI team, I'm Reyansh, the maintainer of mcp-lens. Consider a hypothetical agent run with $41 in attributed costs across 14 calls to 3 MCP servers. Those numbers are illustrative, not a real incident. The question for engineers is how to tie an individual tool call to its cost and trace.

mcp-lens is a self-hosted Apache-2.0 Rust gateway with Streamable HTTP ingress, stdio and HTTP downstream sessions, OpenTelemetry tracing, SQLite cost records and a local dashboard. It computes costs from configured pricing or downstream annotations, not from unobservable LLM calls inside a tool.

The source and reproducible setup are at https://github.com/ReyanshDixit/mcp-lens; the first stable release is still in preparation. If you're accepting story tips, would you consider the MCP observability boundary for your engineering coverage?

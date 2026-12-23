<!-- Published and globally pinned in Announcements: https://github.com/ReyanshDixit/mcp-lens/discussions/24. Do not repost; replace the existing title/body after stable release verification using announcement.md. -->
# mcp-lens: observability and cost attribution for MCP (pre-release)

When an MCP tool call fails or incurs cost, it can be difficult to connect the request, downstream response, latency, caller context, and cost in one place. I started mcp-lens to make that boundary easier to observe.

It is an Apache-2.0, self-hosted Rust gateway with per-server routing for stdio and Streamable HTTP downstreams, OpenTelemetry traces, SQLite observations, cost attribution, a local dashboard, and Prometheus metrics. It does not inspect internal LLM calls or provide built-in authentication or TLS. The source is public; v1.0.0 release artifacts are not published yet. [Start from source and read the limitations](https://github.com/ReyanshDixit/mcp-lens#quick-start).

If you run MCP tools, I would like to hear which signal is hardest to obtain in practice: call failures, latency, identity context, or cost. What would make this gateway useful in your own deployment?

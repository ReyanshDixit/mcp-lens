# LinkedIn launch draft

**Before posting:** Verify stable v1.0.0 is public and the documented quick start works. Use the owner's account. If attaching a dashboard screenshot, use fixture data only; crop out local paths, credentials, and caller details, and add descriptive alt text. Share only one repo link. Follow [professional community policies](https://www.linkedin.com/legal/professional-community-policies): no artificial engagement or unsolicited promotion. Suggested weekday 9–11 AM IST or PT. Schedule a time when you can answer technical questions yourself.

**Post:**

When an AI agent calls a tool, the model trace doesn't always tell you what happened on the other side. Which MCP server handled it? How long did it take? Was the cost measured, estimated, or unknown?

I maintain mcp-lens, a self-hosted Rust gateway that connects those details. It accepts Streamable HTTP, routes to stdio or HTTP servers, and correlates each tool call's OpenTelemetry span with a cost event. Observations stay in SQLite you operate, and the gateway serves a dashboard to inspect them.

It isn't a billing ledger or an authentication proxy. The goal is to make an individual tool call easier to investigate.

Source, architecture, and quick start: https://github.com/ReyanshDixit/mcp-lens

If you operate several MCP servers, what do you wish you could see the moment a tool call fails?

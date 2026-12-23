# r/mcp launch draft

**Hold:** Publish only after the stable v1.0.0 release page and documented quick start are verified. Read the current rules first; if project posts belong in a designated thread, use that thread or skip. Suggested flair: **Showcase** or **Project**, only if available. Suggested slot: weekday 8–11 a.m. Pacific (8:30–11:30 p.m. IST during PDT, 9:30 p.m.–12:30 a.m. during PST).

**Title:** I built mcp-lens: trace an MCP tool call across stdio and HTTP servers

**Body:**

I maintain mcp-lens, an open-source Rust gateway for MCP. I built it around a debugging question: when a tool call fails, can I tell which downstream handled it, how long it ran, and which other spans belong to the same request?

A Streamable HTTP client can connect through the gateway to a stdio or HTTP downstream. Accepted tool calls create correlated trace context and cost observations; export is subject to sampling and observations are best effort. SQLite keeps observations locally, and the dashboard shows recent calls. Auth still belongs at ingress.

When an MCP call fails in your setup, is the first thing you want to see the downstream error, the trace, or the session history?

**Add the repo link only where current rules allow it:** https://github.com/ReyanshDixit/mcp-lens

# r/AI_Agents launch draft

**Hold:** Verify stable v1.0.0 and the quick start. Confirm whether a showcase post is allowed; use a designated thread if the current rules require one. Suggested flair: **Showcase** or **Tool**, if available. Suggested slot: weekday 8–11 a.m. Pacific (8:30–11:30 p.m. IST during PDT, 9:30 p.m.–12:30 a.m. during PST).

**Title:** Breaking down an agent run by MCP tool call, not just total model spend

**Body:**

I maintain mcp-lens. It sits between an MCP client and its tool servers so I can inspect one call at a time: where it went, how it ended, how long it took, and what cost data was available.

It correlates OpenTelemetry spans with cost events and keeps a local SQLite history. Cost can come from a tool-supplied annotation or a configured pricing rule. This is for debugging and attribution, not for invoicing or authenticating callers.

For teams running agents, what would you look up first after a spend spike: the tool, the caller, or the trace that connects everything?

**Repo link (body only if expressly allowed; otherwise separate comment only if current rules permit):** https://github.com/ReyanshDixit/mcp-lens

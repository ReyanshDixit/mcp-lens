# Ben's Bites

## Operator header (do not paste)

- Route: [Ben's official About page](https://www.bensbites.com/about) welcomes replies to his emails. Use a relevant recent issue's reply route only if already a reader; verify it first. No dedicated tool-submission form verified.
- Best time: Tuesday or Wednesday, 9–11 a.m. UK time (2:30–4:30 p.m. IST in winter), or shortly after a relevant issue. Suggested timing, not an official deadline.
- No cold DM, mass mail, paid-partner route or repeated pitch. Human approval and source verification required. Stable release pending; figures in copy are illustrative, not usage claims.

## Paste-ready draft

Subject: What did the agent actually spend on its tools?

Hi Ben, I'm Reyansh, the person building mcp-lens. Say an agent run has an attributed cost of $41 in 14 tool calls across 3 MCP servers. That's a hypothetical example, not a real bill. I'd want to know which tool cost what before deciding how to improve the agent.

I've been exploring a simple way to answer that: put a self-hosted Rust gateway between the agent and MCP servers, record their calls and traces locally, and look at the cost breakdown in a dashboard. The difficult tradeoff is that tools must annotate internal model costs themselves, or operators must accept configured estimates.

The Apache-2.0 source and local setup are at https://github.com/ReyanshDixit/mcp-lens; the stable release is still in preparation. Would this fit a short builder story about the work of making agent workflows measurable?

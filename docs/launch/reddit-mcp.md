# r/mcp  -  HOLD, human verification required

[HUMAN ACTION REQUIRED] No submission yet. Rules checked 2026-12-23.
The requested unauthenticated rules JSON request timed out (curl exit 28,
HTTP 000; an earlier r/mcp request returned 403 HTML). The
[current rules page](https://www.reddit.com/r/mcp/about/rules/) shows an
empty rules shell to a logged-out reader; old Reddit rules were inaccessible.
This is not proof the subreddit permits project promotion.

**Before posting:** verify live rules, promotional threads, allowed links,
AI-assisted writing, account eligibility and actual flair; ask moderators
once if unclear. Proceed only if the stable release gate and permission
are satisfied. Suggested flair: Showcase/Project, conditional on its
existence and rules. Suggested slot: one weekday 9-11 a.m. Pacific
(10:30 p.m.-12:30 a.m. IST in winter; 9:30-11:30 p.m. in summer). This is
a scheduling preference, not a measured optimal time. No reposts after
removal. If AI-written posts are prohibited, discard the draft below.

## Conditional draft (do not paste until rules are confirmed)

**Title:** A self-hosted MCP gateway for tracing a failed tool call across stdio and HTTP

**Body:**

I maintain mcp-lens, an Apache-2.0 Rust gateway for the Model Context Protocol, and wanted to share one design problem I ran into: a tool call can fail several layers away from the client, but the logs that explain its outcome and the metadata that identify the call are often separate.

The gateway accepts session-based Streamable HTTP and routes to configured stdio or HTTP downstream servers. Each accepted tool invocation gets an invocation identifier for correlating its cost event with tracing data. OpenTelemetry exports sampled spans; SQLite stores observations locally, and the dashboard lets you filter recent calls by server and tool.

I kept routes separate rather than merging all servers into a single namespace. For example, with two servers configured, an agent connects to /mcp/fs or /mcp/db. That avoids naming collisions and gives each server an independent session lifecycle. Unknown or disabled routes are rejected before a downstream session is created.

One caveat: this is observability, not a complete authentication or billing solution. Caller identity is asserted metadata, TLS and authentication belong at an operator-managed ingress, and cost attribution cannot see an LLM request hidden inside a downstream tool unless the tool reports its usage.

The source is available at https://github.com/ReyanshDixit/mcp-lens (if links are allowed here). I used AI assistance during development and drafting and have reviewed the implementation.

For people operating multiple MCP servers: would you prefer to debug failures from a call-level trace, downstream logs, or the MCP session history?

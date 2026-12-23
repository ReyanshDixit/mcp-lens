# X launch thread

**Operator notes (do not publish):** Hold until stable v1.0.0 is publicly released, the released quick start and artifact gates are verified, and the owner approves publication. Ten numbered copy blocks, one per post in order. The $41 example is hypothetical and matches a verified local synthetic run (see [demo evidence](demo-evidence.md)); repeat on the released build. Never represent a synthetic amount or screenshot as customer spend. Follow the [X authenticity rules](https://help.x.com/en/rules-and-policies/authenticity); do not repeatedly post, tag unrelated accounts, solicit artificial engagement, or imply endorsement. OpenTelemetry is named because the integration is real; no unsolicited account tag is needed.

[IMAGE post 1: Attach a reviewed actual dashboard capture from the synthetic demo, with alt text stating "Synthetic demonstration data, not actual customer spend." If the actual demo verifies $41.00, the screenshot may show that observed synthetic amount; never manually alter it.]

[IMAGE post 3: Attach the reviewed synthetic call detail with correlation and trace hierarchy; alt text should describe the visible server, tool and trace rows without including private IDs.]

[IMAGE post 5: Attach the reviewed synthetic cost dashboard, with alt text "Synthetic cost breakdown by server, tool and caller." Use only current released-build captures; existing seeded screenshots are useful references but are not the 14-call demo.]

## Post 1

Imagine 14 calls across 3 MCP servers and $41 in attributed cost. Which tool drove it? That's a synthetic pricing example, not customer spend. I maintain mcp-lens to make MCP-boundary traces, outcomes and cost attribution easier to inspect.

## Post 2

mcp-lens is a self-hosted Rust gateway for MCP. It accepts Streamable HTTP sessions, forwards to configured stdio or HTTP servers, and keeps per-server sessions separate. Your agents and existing tools don't have to move to a hosted platform.

## Post 3

A timeout is more useful when you can follow the invocation behind it. mcp-lens correlates a tool-call UUID, server, tool, trace and span IDs with its cost event, so you can inspect the call and any related locally observed spans.

## Post 4

One process serves the dashboard, health endpoints and Prometheus metrics. Cost events and sampled spans are retained in local SQLite; sampled OpenTelemetry spans can also go to your collector. Storage and deployment remain yours.

## Post 5

Pricing is configurable per server or tool: Fixed, Duration or Token. Explicit downstream cost annotations take precedence. That means you can distinguish reported cost from a configured estimate instead of treating both as an unquestionable invoice.

## Post 6

The math is integer micro-cents: $1 = 100,000,000 units. At $3/M prompt tokens and $15/M completion tokens, 1,000 prompt + 500 completion tokens cost $0.003 + $0.0075 = $0.0105 (1,050,000 micro-cents). No floating-point money.

## Post 7

Important limits: the gateway cannot see LLM calls inside a tool unless it reports cost or tokens. Cost delivery is best-effort, USD-only, and not billing-grade. Authentication and TLS belong at a trusted reverse proxy; caller metadata is not verified identity.

## Post 8

Want to try it? Start with the documented local fixture, then point your config at a real MCP server. The source quick start covers startup, health, initialization and a tool call: https://github.com/ReyanshDixit/mcp-lens

## Post 9

This complements OpenTelemetry, rather than replacing application instrumentation. Keep tracing internal model calls where they actually happen; the gateway observes the MCP boundary. Export sampled spans to the collector you already operate.

## Post 10

What does your MCP observability stack look like today? Reply with the tools you use and the hardest question to answer: who made a call, why it failed, or what it cost. I'm looking for concrete debugging feedback.

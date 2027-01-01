---
title: "Tracing MCP tool calls without losing sight of cost"
published: false
description: "A local Rust gateway, a stateful MCP session, and the limits of protocol-level cost attribution."
tags: rust, observability, opensource, ai
---

<!-- Operator only (remove before publishing): HOLD until verified stable release and source smoke. See https://dev.to/guidelines-for-ai-assisted-articles-on-dev/ and the accurate AI-disclosure selector in the editor; no AI-generated comments. Suggested weekday 8–11 AM PT / evening IST. Preserve the public AI-disclosure line below. -->

> Disclosure: I maintain mcp-lens. This article was drafted with an AI writing tool from the project's source and documentation. Review the commands and conclusions before relying on them.

A tool call can be slow, expensive, or unsuccessful. Those are three different questions, and an agent's chat transcript is usually a poor place to answer any of them. Imagine a deployment where one agent invokes a filesystem tool, another queries a search server, and a third asks a document extraction tool to run. They may share an MCP client interface, but each server has different latency, failure modes, and pricing. A single aggregate request count tells you surprisingly little.

[mcp-lens](https://github.com/ReyanshDixit/mcp-lens) is an Apache-2.0 project that approaches this problem by observing the Model Context Protocol boundary. It is a self-hosted Rust gateway between a Streamable HTTP MCP client and configured stdio or Streamable HTTP servers. This walkthrough explains how its trace and cost records fit together, and how to reproduce a tool call locally without paying an API provider.

## Place the gateway at the protocol boundary

A downstream tool invocation is not just an arbitrary HTTP request. First, an MCP client initializes a session and negotiates capabilities. It then sends requests using the session ID and protocol version. The gateway needs to route that session consistently, or its observability would come at the expense of correctness.

The project's layout separates protocol logic, process wiring, SQLite persistence and HTML rendering:

```text
Agent -> HTTP listener -> server-specific rmcp session
                             |
                             v
                       stdio or HTTP MCP server
                             |
                       result/error/timeout
                             |
                         tool span -> OTLP
                             |
                         cost event -> SQLite
                             |
                         result to agent
```

In practice the gateway associates each accepted invocation with a UUID and trace/span identifiers. It extracts W3C context from request metadata when available, starts a child span or a new root when the parent is invalid, forwards the invocation, and records the outcome. The span records such attributes as the MCP method, session, protocol version, tool and routed server. A corresponding cost event carries the same invocation identity and trace identifiers, even though sampled-out spans may not be exported.

Cost computation and durable persistence are asynchronous. That avoids making a slow SQLite write part of the normal downstream response path, but it also means a freshly completed call may not be visible in the dashboard immediately. This is an observability system, not an exactly-once financial ledger.

## Reproduce a complete call locally

Install Rust with rustup, and make sure Python 3 is available to run the bundled fixture. The repository pins Rust 1.100.1. These commands use the source checkout rather than assuming published release binaries or images are available.

```sh
git clone https://github.com/ReyanshDixit/mcp-lens.git
cd mcp-lens
cp mcp-lens.example.toml mcp-lens.toml
cargo run --locked -p mcp-lens-gateway -- --config mcp-lens.toml
```

The example enables a stdio fixture named `local-tools`, registers a disabled HTTP server and configures a default fixed rate for the local fixture. It is intended for local evaluation, not production. An OTLP collector is optional for the local dashboard. In another terminal, check that the gateway is running:

```sh
curl -fsS http://127.0.0.1:8080/healthz
curl -fsS http://127.0.0.1:8080/readyz
```

Readiness can report an individual server as down while the gateway itself is ready, so inspect the server status alongside the HTTP status. Next, initialize a session. The example explicitly keeps the response headers to extract the session token; omitting that detail makes many naive curl examples fail.

```sh
url=http://127.0.0.1:8080/mcp/local-tools
headers=$(mktemp)
curl -fsS -D "$headers" "$url" \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"local-smoke","version":"1"}}}'
session=$(awk 'tolower($1)=="mcp-session-id:" {gsub(/\r/,"",$2); print $2}' "$headers")
rm -f "$headers"
test -n "$session" || exit 1
curl -fsS "$url" \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -H "Mcp-Session-Id: $session" -H 'MCP-Protocol-Version: 2025-11-25' \
  -d '{"jsonrpc":"2.0","method":"notifications/initialized"}'
curl -fsS "$url" \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -H "Mcp-Session-Id: $session" -H 'MCP-Protocol-Version: 2025-11-25' \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{}}}'
```

The fixture returns an `echo` text result, potentially inside server-sent event framing. This is a fixture-specific example; with a real downstream, discover its tools with `tools/list` instead.

Open [the calls page](http://127.0.0.1:8080/calls) after background attribution completes. On a fresh database, the echo invocation records 100,000 micro-cents, equivalent to $0.001. The details page correlates the operation with its trace; the cost page groups data by server, tool and caller.

![Dashboard with synthetic fixture data](https://raw.githubusercontent.com/ReyanshDixit/mcp-lens/main/docs/screenshots/after-summary.png)

This screenshot comes from a separate synthetic demonstration, not the single-call run above.

## Represent money as integer units

Floating-point arithmetic is not necessary for these calculations. The gateway uses 100,000,000 micro-cents per US dollar and checked arithmetic with round-half-up division.

Suppose a tool reports 1,000 prompt tokens and 500 completion tokens. With rates of $3 per million prompt tokens and $15 per million completion tokens:

| Bucket | Integer calculation | Micro-cents |
| --- | --- | --- |
| Prompt | 1,000 × 300,000,000 / 1,000,000 | 300,000 |
| Completion | 500 × 1,500,000,000 / 1,000,000 | 750,000 |
| Total | sum | 1,050,000 |

That is $0.0105. The project's token model rounds each bucket before summing. The fixed model is simpler: 100,000 means $0.001 per call. A duration model charging 5,000,000 micro-cents per second ($0.05) attributes 7,500,000 micro-cents to a 1,500 ms call.

A downstream tool can also provide its own total through metadata on the tool result:

```json
{
  "_meta": {
    "cost": {
      "total_micro_cents": 1050000,
      "prompt_tokens": 1000,
      "completion_tokens": 500,
      "currency": "USD"
    }
  }
}
```

These are example values, not a claim about what the tool actually spent. An explicit valid total takes precedence over configured pricing. Otherwise the exact tool model overrides the server-wide model. Missing tokens for a token-priced call produce a warning and a zero-cost event rather than a failed tool invocation. Malformed and unsupported-currency annotations are ignored; computation failures are logged. If a cost write fails, the original result is still returned.

There is a hard boundary here: a search server might call an embedding service internally or an extraction server might invoke a language model. The gateway cannot see the internal provider request, its token counts or invoice. Accurate token attribution requires a trustworthy annotation from the downstream server. Fixed and duration rates are estimates, and caller metadata is not authentication.

## Make failures observable

Many debugging sessions start with one question: is the tool unhealthy, or is the gateway overloaded? Read `/metrics` to inspect call counters by server/tool/status, cumulative attributed micro-cents, a duration histogram and the inflight gauge.

```sh
curl -fsS http://127.0.0.1:8080/metrics
```

The project also provides SQLite retention, concurrency limits, configurable downstream timeouts, and graceful shutdown. The distinction between admission rejection and downstream error is important: calls rejected before admission do not generate tool spans or cost events. The separate admission metric distinguishes those rejections from actual tool failures.

For a more demanding experiment, the repository includes a repeatable stateful load driver, described in its [baseline report](https://github.com/ReyanshDixit/mcp-lens/blob/main/docs/load-test-baseline.md). It exercises complete sessions and checks persisted events, rather than firing independent stateless HTTP requests. Treat its historical measurements as measurements of that fixture and build, not a performance guarantee for real tools.

## Deploy with the boundary in mind

A local quick start is not a secure public deployment. Put the gateway behind an authenticated TLS reverse proxy; restrict access to the dashboard and metrics; bind it to a private interface; and establish a trust policy for identity and downstream cost annotations. Review retention and backup settings before recording operational traffic. SQLite storage is designed for a single gateway instance, not a distributed accounting service.

The architecture is useful because it answers a constrained question: what did the agent request across the MCP boundary, how did that call end, and what amount could the gateway attribute from available data?

If you operate MCP tools, compare a real tool's annotated cost with your provider records and decide whether those differences are acceptable for your purpose. The source, examples and limitations are available in the [project repository](https://github.com/ReyanshDixit/mcp-lens). Feedback on real transport compatibility, pricing annotations and observability gaps is particularly useful.

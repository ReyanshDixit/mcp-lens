# Post 2: one identity for a call and its cost

**Status: draft.** Keep the code excerpt as plain text or a readable image, not Markdown fences in LinkedIn. The verified source is [protocol.rs](../../../crates/mcp-lens-core/src/protocol.rs#L379) and [trace_context.rs](../../../crates/mcp-lens-core/src/trace_context.rs#L159). The real sample stores 14 matching pairs. No claim that every accepted call has a durably stored span or cost event.

## Copy

A tool call should have one identity across logs, traces and cost records.

In mcp-lens, the cost attribution path creates a UUID for each accepted invocation. It does not use the client's JSON-RPC request ID as a globally unique identifier, because separate MCP sessions can reuse the same request IDs.

The gateway starts an OpenTelemetry span for the call, sets mcp.tool.call.id and copies the trace ID and span ID back to the cost observation.

The relevant Rust lines are:

let (trace_id, span_id) = span.correlate(call.id());
call.correlate(trace_id, span_id);

The rest of the path records the server and tool names, outcome, latency and exact integer micro-cents in SQLite. The cost record carries the same identifiers as the span, so the dashboard can connect an individual call to its trace.

We preserve valid incoming W3C trace context on tools/call. A new root is used if the context is invalid.

Two important limits: span sampling can omit an exported span, and asynchronous cost persistence can fail. This is observability, not an exactly-once billing ledger.

The synthetic fixture demonstrated 14 matched cost events and spans across three independently initialized MCP sessions.

AI-assisted draft; reviewed by the maintainer.

Source and reproducible example: https://github.com/ReyanshDixit/mcp-lens

#Rust #OpenTelemetry #MCP

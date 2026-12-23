# Post 5: the launch

**Status: HOLD. [HUMAN ACTION REQUIRED]** Publish only once the actual v1.0.0 stable tag and GitHub Release, four native checksums, and both GHCR architectures are verified using [the release runbook](../../release-runbook.md), the audience is ready, and any outstanding findings are dispositioned. At drafting there was no stable tag or published release. The first line is deliberately conditional on this gate; if the gate fails, do not publish as a launch. Future auth, durable delivery and stateless protocol are investigation priorities, not commitments or release dates.

## Copy (after the gate passes)

mcp-lens v1.0.0 is available: self-hosted observability and cost attribution for MCP tool calls.

When an agent calls tools across several MCP servers, I want to answer a simple question: which invocation contributed to latency, errors or estimated spend?

To make that visible, mcp-lens runs as a Rust gateway between a Streamable HTTP MCP client and configured stdio or HTTP downstream servers. It routes each server independently, propagates W3C trace context, and correlates OpenTelemetry spans with cost events.

It retains observations in SQLite and renders a dashboard on the same listener. You can inspect calls and traces, break down configured costs by server, tool and caller, and monitor Prometheus metrics. Configuration uses TOML with environment overrides.

There is also a reproducible synthetic demo: fourteen calls across three separate MCP sessions, with $41 in configured fixed costs. It is not actual LLM spend.

What it doesn't do is equally important. Hidden model usage needs downstream cost or token annotations. Caller identity is self-asserted unless a trusted ingress verifies it. Authentication and TLS belong at that ingress. Asynchronous persistence is best-effort, and the newer stateless MCP lifecycle is not supported.

Built-in authentication, more durable event delivery and stateless protocol support are areas worth exploring, not promises about upcoming releases.

My ask is specific: if your team operates MCP in production, what would stop you from evaluating this gateway in a test environment?

Source, quick start and limitations: https://github.com/ReyanshDixit/mcp-lens

AI-assisted draft; reviewed by the maintainer.

#MCP #AIObservability #OpenTelemetry #Rust #AIAgents

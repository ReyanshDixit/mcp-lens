# Post 1: the problem

**Status: draft.** Use after reviewing the [demo evidence](../demo-evidence.md). The $41 is synthetic, not a real bill or a customer incident. Human action required: repeat the demo, capture its actual summary screen, label it "Synthetic workload; not provider spend", crop to show 14 calls and $41.00, and remove private details. Suggested alt text: "mcp-lens summary for a synthetic fourteen-call workload across three configured servers, total configured cost forty-one dollars." Verify the first two lines in the mobile composer. Use the repository link only in the first comment, not the body; no claim about algorithm preference.

## Copy

14 MCP tool calls. Three downstream servers. $41 in configured costs.
Which tool accounted for most of it?

I tested this with a synthetic workload, not a real provider bill. The three servers ran locally, each with its own MCP session, and the calls shared a trace.

MCP gives agents a common way to invoke tools. It doesn't automatically give an operator a joined view of caller identity, tool latency, errors and the cost attributable to that invocation.

A search tool may make its own model requests internally. Those tokens are invisible at the MCP boundary unless the tool reports them. Without that information, a fixed cost or a duration-based estimate is a useful approximation, not actual model spend.

The experiment made me think about how teams investigate costs alongside traces rather than inspecting unrelated logs.

Is this a problem for your team when running MCP in production?

AI-assisted draft; reviewed by the maintainer.

#MCP #AIObservability #OpenTelemetry

## First comment (manual)

The reproducible local fixture and evidence: https://github.com/ReyanshDixit/mcp-lens/blob/main/docs/launch/demo-evidence.md

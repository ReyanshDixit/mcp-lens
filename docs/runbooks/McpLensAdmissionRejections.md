# McpLensAdmissionRejections

## What this means

**Trigger:** warning; any increase in
`mcp_lens_admission_rejected_total` over 5 minutes, grouped by
`job`, `instance`, `server`, `reason`.

## First 3 debugging steps

1. Break down rejection reason:
   ```promql
   sum by (instance, server, reason) (increase(mcp_lens_admission_rejected_total[5m]))
   mcp_lens_inflight_requests
   ```
2. `global_limit` and `per_server_limit` indicate tool-call admission
   capacity; when both apply global has priority.
3. `shutting_down` may be expected during planned maintenance.
   A saturated pre-session POST returns HTTP 503; a rejected negotiated
   tool call returns JSON-RPC `-32004`. No tool invocation/cost event/tool
   span is created for rejected admission. It may have a separate legacy
   HTTP observation. Readiness alone does not detect exhausted capacity.

## Mitigate

- Apply ingress rate and connection limits; use bounded jittered client
  backoff. Never blindly retry a request whose side effects are ambiguous.
- Reduce other load on overloaded downstreams. Review global/per-server
  limits and [scaling guidance](../scaling.md) before increasing capacity.
- For planned shutdown, drain gracefully and suppress only the expected
  maintenance signal on that instance. Unexpected shutdown requires investigation.

## Known false positives

- Planned shutdown or controlled overload tests can produce expected rejections. Alert means actual admission denial, not necessarily an unexpected outage.

## When to escalate

Check rejection increases cease while representative traffic succeeds.
Do not infer capacity from an idle/no-data interval. Escalate persistent
load or unexpected shutdown to deployment/downstream owners and record
changes in the [incident template](../incident-template.md).

# McpLensReadinessDown

## What this means

**Trigger:** critical; `up{job="mcp-lens"} == 0` or
`probe_success{job="mcp-lens-readiness"} == 0` for 2 minutes.
Scrape and readiness alerts may be separate series; labels `job`, `instance`.

## First 3 debugging steps

1. Check Prometheus target discovery and probe logs: distinguish scrape
   connectivity/authentication from gateway readiness.
2. From the trusted host, using its actual configured host/port/ingress:
   ```sh
   curl -fsS http://127.0.0.1:8080/healthz
   curl -sS -i http://127.0.0.1:8080/readyz
   curl -fsS http://127.0.0.1:8080/metrics
   ```
3. Inspect readiness JSON `failed_checks` and `servers`. A down enabled
   server may be reported even when global readiness is HTTP 200.
   Inspect supervisor logs/exit status, recent deployments, startup config,
   default-tenant storage reachability, disk and TLS/ingress failures.

## Mitigate

- Restore monitoring route or credentials if the gateway is healthy.
- Isolate an unhealthy instance from new traffic if another healthy
  instance exists; preserve session stickiness for remaining sessions.
- Fix underlying config/storage/network failure. Restart gracefully only
  after understanding the cause; use the [rollback guide](../rollback.md)
  for a bad release. Do not expose the private listener to fix probes.

## Known false positives

- A planned restart or monitoring credential/network failure can trigger the alert without a gateway defect. Confirm from the authorized local host. Downstream-only failures can coexist with global HTTP 200.

## When to escalate

Require healthy scrape, readiness HTTP 200 and intended enabled servers
up, then an approved non-mutating tool check. Recovering readiness does not
prove lost observations were recovered. Escalate sustained unavailability
to the deployment owner immediately; if storage is implicated, follow
[McpLensStorageErrors](McpLensStorageErrors.md). Record UTC impact/evidence
in the [incident template](../incident-template.md).

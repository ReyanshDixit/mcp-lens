# Incident record template

Keep private if it includes user data, vulnerability details, internal
topology, customer impact or unreleased fixes. Redact credentials, caller
identities, session IDs, private trace attributes and database contents
before sharing. Follow [SECURITY.md](../SECURITY.md) for vulnerabilities.

## Summary

- Incident ID:
- Status (investigating / mitigated / resolved / follow-up open):
- Severity (operator-defined):
- Owner and backup:
- Detected / acknowledged / mitigated / resolved (UTC):
- Affected environment, instances and downstream server names:
- Exact gateway version, commit and container digest (if applicable):
- Detection source (alert, monitor, report):
- User-visible impact, time range and scope:
- Known or suspected data/telemetry loss:

## Evidence

- Alert labels, values, windows and dashboard range:
- Health/readiness responses and per-server states:
- Relevant sanitized logs/correlation IDs (restricted location):
- Trace/cost or storage observations:
- Last known good version/config, recent changes:
- Relevant host/storage/collector evidence:
- Unknowns (distinguish observation from inference):

## UTC timeline

| Timestamp | Observation or action | Owner | Result/evidence |
| --- | --- | --- | --- |
| | | | |

## Mitigation and recovery

- Containment action and authorization:
- Changes made (exact config/commit/digest):
- Rollback plan, backup reference and restoration verification:
- Recovery checks (health, readiness, non-mutating tool, storage, telemetry):
- Residual impact or irrecoverable data:
- Approved communications and recipients:

## Follow-up

| Action | Owner | Due date | Evidence required to close |
| --- | --- | --- | --- |

- Root cause (or current evidence-supported hypothesis):
- Contributing factors:
- What detection/response worked or failed:
- Regression test or monitoring change:
- Closure reviewer, date and remaining accepted risk:

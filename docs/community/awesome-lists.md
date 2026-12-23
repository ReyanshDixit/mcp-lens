# Awesome-list eligibility and submission plan

Checked 2026-12-23 against the public default branches, GitHub metadata, and the mcp-lens source checkout. This is an eligibility audit and record of one submission, not a claim of acceptance. The owner fork and the single PR were created after the read-only audit.

## Project state

- Repository: [ReyanshDixit/mcp-lens](https://github.com/ReyanshDixit/mcp-lens), public, unarchived, Apache-2.0, Rust.
- Reviewed source: [main at e5389b56c7152295fcf3d352c3543b22a5862957](https://github.com/ReyanshDixit/mcp-lens/tree/e5389b56c7152295fcf3d352c3543b22a5862957).
- [GitHub repository metadata](https://api.github.com/repos/ReyanshDixit/mcp-lens) returned creation time `2026-12-22T05:13:48Z`, `stargazers_count: 0`, `archived: false`, and SPDX identifier `Apache-2.0`. Repository age is roughly one day; do not imply established adoption.
- [GitHub releases API](https://api.github.com/repos/ReyanshDixit/mcp-lens/releases) returned an empty list, and `git ls-remote --tags https://github.com/ReyanshDixit/mcp-lens.git` returned no tags. The project can be built from source, but v1.0.0 has not shipped. Do not claim package availability, a published Docker image, stable release, or certified production readiness.

## Candidate audit

| Candidate | Actual published policy and evidence | Eligibility now |
| --- | --- | --- |
| [punkpeye/awesome-mcp-servers](https://github.com/punkpeye/awesome-mcp-servers) | [CONTRIBUTING at 27d0c81](https://github.com/punkpeye/awesome-mcp-servers/blob/27d0c81b97dd7de56024be6db7a698ba8188715a/CONTRIBUTING.md) requires a Glama MCP server listing backlink before merge, a public installable repository, and one concise alphabetical entry. [README](https://github.com/punkpeye/awesome-mcp-servers/blob/27d0c81b97dd7de56024be6db7a698ba8188715a/README.md) includes existing local MCP gateway/proxy entries. | **Blocked.** No verified Glama listing or backlink in mcp-lens README; do not fabricate a listing, submit a premature PR, or change product metadata merely to bypass a requirement. No star or age minimum was found in CONTRIBUTING. |
| [modelcontextprotocol/servers](https://github.com/modelcontextprotocol/servers) | [CONTRIBUTING at 27190e1](https://github.com/modelcontextprotocol/servers/blob/27190e142ff46b7795382ebdb54bff916d751726/CONTRIBUTING.md) says, "We accept issues, not pull requests." It also explicitly excludes third-party server listings, directs discovery to the MCP Registry, and reserves PRs for maintainers. | **Not eligible.** No listing PR or issue workaround. Registry publication is a separate workflow subject to its own requirements. |
| [e2b-dev/awesome-mcp-gateways](https://github.com/e2b-dev/awesome-mcp-gateways) | [README at 1c0a101](https://github.com/e2b-dev/awesome-mcp-gateways/blob/1c0a1011c2a5e095f21bb57a6acc341f6158fe0e/README.md) states the open-source threshold: "200 stars and 2 contributors or more." No CONTRIBUTING file was present in the checked checkout. | **Blocked.** Zero stars is below the threshold regardless of contributor count; do not request artificial stars or use the commercial category. |
| [ai-gateways/awesome-ai-gateways](https://github.com/ai-gateways/awesome-ai-gateways) | [Guidelines at b2e7ea7](https://github.com/ai-gateways/awesome-ai-gateways/blob/b2e7ea7349e2f71bf5c71fdeb5c2faa78a4eb138/contributing.md) request a maintained public documented project and at least 200 GitHub stars or an established company/foundation maintainer. The README has an MCP Gateways section. | **Defer.** A day-old independently maintained project with zero stars does not meet the stated adoption bar. |
| [punkpeye/awesome-mcp-devtools](https://github.com/punkpeye/awesome-mcp-devtools) | [CONTRIBUTING at 0b70491](https://github.com/punkpeye/awesome-mcp-devtools/blob/0b704918976f0c6c08e14746dd97a312bca3380e/CONTRIBUTING.md) welcomes contributions and requests one accurate, concise, alphabetically positioned entry in the existing style. [Utilities / Proxies and Gateways](https://github.com/punkpeye/awesome-mcp-devtools/blob/0b704918976f0c6c08e14746dd97a312bca3380e/README.md#proxies-and-gateways) already contains MCP logging and routing proxies. No stated minimum star count, project age, stable release, or reciprocal link was found in the inspected guidelines. | **Eligible for consideration.** mcp-lens is a source-buildable MCP gateway, not merely a general observability SDK. The entry must disclose source-only prerelease status in its PR description. Acceptance is up to maintainers. |

The actual default branches were shallow-cloned read-only. An exact case-insensitive search for `ReyanshDixit/mcp-lens` in the selected README yielded no entry. Public [GitHub PR search](https://github.com/punkpeye/awesome-mcp-devtools/pulls?q=is%3Apr+%22ReyanshDixit%2Fmcp-lens%22) and author search returned zero matching PRs and the API reported `incomplete_results: false`. Recheck both immediately before submission; search indexing can lag. Do not confuse this project with unrelated repositories that share the same name.

## One submitted contribution

Choose **punkpeye/awesome-mcp-devtools**, under Utilities / Proxies and Gateways. The primary servers list requires a backlink we do not have, the official reference servers list has retired third-party listing PRs, and the two gateway lists have unmet adoption requirements. The guidelines allow documented source builds; this submission explicitly discloses that stable v1.0.0 is not available.

PR title: `Add ReyanshDixit/mcp-lens`

PR description submitted (owner affiliation and AI assistance disclosed):

> This is a self-submission on behalf of the maintainer of [ReyanshDixit/mcp-lens](https://github.com/ReyanshDixit/mcp-lens), prepared with AI assistance. The project is a self-hosted Rust MCP gateway for collecting per-call OpenTelemetry traces and SQLite cost observations, with per-server routing, a dashboard, and Prometheus metrics. Source builds and configuration are documented; stable v1.0.0 artifacts have not been published. Authentication and TLS require external ingress.
>
> This changes one README entry under Utilities / Proxies and Gateways, using the existing language marker and alphabetical placement. Thank you for considering it.


The submitted change is one added line and no unrelated reformatting. The local patch was checked against the inspected upstream commit with `git diff --check` and `git apply --check`. It uses the list's existing Rust language marker only in the external README; the mcp-lens repository itself retains its no-emoji convention.

## Verified submission and equivalent human-run commands

Actual submission: [PR #603](https://github.com/punkpeye/awesome-mcp-devtools/pull/603), open and unmerged, 1 file, 1 addition, 0 deletions. Fork `ReyanshDixit/awesome-mcp-devtools`, commit `272b4256fa6b17f1b78b0dfbcdca1eb36eb238c0`, tree `0e600a0beb5dfdafb10ccc2ab3b4ad13f518d57b`. GitHub CLI had no login; the owner UI created the fork and opened the PR, and the GitHub connection created the verified branch/commit. **Do not rerun the submission commands below**: they are a reproducibility reference for the already completed action. Proceed on another contribution only after rechecking its requirements and weekly budget. Run from a clean directory with GitHub CLI authenticated as the repository owner. Inspect the target of every write; do not push to upstream.

```sh
gh auth status
gh pr list --repo punkpeye/awesome-mcp-devtools --state all --search '"ReyanshDixit/mcp-lens"'
gh pr list --repo punkpeye/awesome-mcp-devtools --state all --author ReyanshDixit
# Stop if an entry or relevant PR exists, or guidelines have changed.
gh repo fork punkpeye/awesome-mcp-devtools --clone=false
git clone https://github.com/ReyanshDixit/awesome-mcp-devtools.git
cd awesome-mcp-devtools
git remote add upstream https://github.com/punkpeye/awesome-mcp-devtools.git
git fetch upstream main
git remote -v
git switch -c docs/add-reyanshdixit-mcp-lens upstream/main
# Read CONTRIBUTING.md and inspect the current category before editing.
python3 - <<'PY'
from pathlib import Path
p = Path("README.md")
s = p.read_text()
assert "reyanshdixit/mcp-lens" not in s.lower(), "entry already present"
anchor = "- [punkpeye/mcp-proxy](https://github.com/punkpeye/mcp-proxy)"
lines = s.splitlines(keepends=True)
positions = [i for i, line in enumerate(lines) if line.startswith(anchor)]
assert len(positions) == 1, "upstream list changed; review placement"
assert s.index("### Proxies and Gateways") < s.index(anchor) < s.index("### Development Tools")
entry = ("- [ReyanshDixit/mcp-lens](https://github.com/ReyanshDixit/mcp-lens) "
         + chr(0x1F980) + " - Self-hosted MCP gateway with per-server routing, OpenTelemetry tracing, "
         "SQLite cost attribution, a dashboard, and Prometheus metrics.\n")
lines.insert(positions[0] + 1, entry)
p.write_text("".join(lines))
PY
git diff --check
git diff -- README.md
# Confirm the diff contains precisely one added entry before committing.
git add README.md
git commit -m "Add ReyanshDixit/mcp-lens"
git push origin HEAD
# Copy the owner-reviewed PR description into pr-body.txt outside the diff.
gh pr create --repo punkpeye/awesome-mcp-devtools --base main \
  --head ReyanshDixit:docs/add-reyanshdixit-mcp-lens \
  --title "Add ReyanshDixit/mcp-lens" --body-file pr-body.txt
```

Do not execute if the chosen branch or fork belongs to another account. If the upstream README has changed, stop, review the new list and adjust only the new entry.

## Cadence and follow-up

At most **one awesome-list PR in any rolling seven-day window across all lists**, not one per list. PR #603 consumes the submission budget beginning 2026-12-23. No other awesome-list PR while this one is open or within seven days. Record its real URL, date, status, and maintainer response in the weekly review. While it is open, avoid duplicate submissions elsewhere; no automated follow-up comments, no mass cross-posting, no sham stars or undisclosed promotional accounts. If rejected or the requirements change, respect the decision and revisit only when the project genuinely meets the criteria.

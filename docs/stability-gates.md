# Stability gates for v1.x

A release is ready only when all applicable checks below pass, the required
GitHub status checks are enforced on main, and a maintainer has reviewed
the diff, any security or license policy changes, and the release evidence.
A passing release-candidate workflow is required before a stable tag; see
[the release runbook](release-runbook.md).

## Required evidence per pull request

Shell checks require Bash, Git, awk and Python 3.11+ (stdlib only). Hosted
runner dependency installs use checksum-verified pinned versions. All four
smoke outcomes must pass for CI to be green; an earlier failed step blocks
merge even if subsequent steps cannot run.

| Gate | Minimum / pass criterion | Enforcement |
| --- | --- | --- |
| Formatting | No rustfmt drift | `.github/workflows/ci.yml`, job `rust`: `cargo fmt --all --check` |
| Release compilation | All workspace crates build from Cargo.lock; dependencies are fetched then compilation is frozen | `.github/workflows/ci.yml`, job `rust` |
| Strict lint | No Clippy warnings across workspace targets | `.github/workflows/ci.yml`, job `rust`: `cargo clippy --workspace --all-targets --locked --frozen -- -D warnings` |
| Test stability | Two independent complete workspace test runs; at least **90 passed tests on each run**, zero failures; ignored tests do not count | `.github/workflows/ci.yml`, job `rust`; `scripts/count-tests.sh` (also self-tested) |
| Smoke coverage | All four scenarios below must pass on every PR, with two native architectures for container smoke | `.github/workflows/ci.yml`, job `rust`; `.github/workflows/docker-verify.yml`, job `smoke` |
| Vulnerability inventory | No advisories or denied informational warnings | `.github/workflows/ci.yml`, job `audit`; `.cargo/audit.toml` |
| Dependency policy | All license, advisory, ban and source checks pass | `.github/workflows/ci.yml`, job `deny`; `deny.toml` |
| Documentation coverage | All public serialized config fields in the correct README tables; all supported HTTP route patterns documented; existing known limitations remain visible | `.github/workflows/ci.yml`, job `doc-coverage`; `scripts/check-doc-coverage.sh`, `scripts/check-endpoint-coverage.sh`, `scripts/doc-coverage.py`, `scripts/check-stability-contract.sh` |
| Backwards compatibility | No changes to applied migrations, no removed/changed serialized config keys/types within a major version, no change to monetary unit | `.github/workflows/ci.yml`, job `doc-coverage`; `scripts/check-stability-contract.sh` and existing monetary/workspace smoke tests |
| Release scripts | Artifact verification and tag gate fixtures all pass | `.github/workflows/ci.yml`, job `release-scripts`; `scripts/test-release-scripts.sh`, `scripts/verify-release-artifacts.tests.sh` |
| SBOM | Produce validated CycloneDX JSON matching every locked package and upload as an Actions artifact | `.github/workflows/ci.yml`, job `sbom`; `scripts/generate-sbom.sh`, `scripts/install-security-tool.sh` |
| Container vulnerability scan | Both built Linux images have zero HIGH/CRITICAL findings in Trivy's current vulnerability database; scanner failures fail the job | `.github/workflows/docker-verify.yml`, job `smoke`; `.github/workflows/release.yml`, job `docker-publish`; `scripts/scan-container.sh`, `scripts/install-security-tool.sh` |

The baseline at the time this policy was authored was 100 actual passing
Rust tests and one ignored local Docker test, not 94. The 90 floor
is a deliberate buffer for intentional consolidation without allowing a
substantial coverage drop. The floor is independently enforced on both
logs, not a combined total of two runs. A malformed or missing test summary,
a nonzero Cargo exit, a failed test, or fewer than 90 passes is a hard
failure; shell pipefail preserves the Cargo exit through tee. To raise the
floor as coverage grows, change the explicit `minimum=90` in
`scripts/count-tests.sh`, update its self-test fixtures and this document
together, and review the change. Do not lower it to conceal regressions.

## Native platform checks

The `native-platform` matrix builds and runs the applicable workspace tests and
Clippy on native macOS Intel (`macos-15-intel`), macOS Arm64 (`macos-15`), and
Windows x64 (`windows-2025`), using the [GitHub-hosted runner labels](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).
Each verifies the compiler host triple and Python fixture executable; each
requires at least 90 actual passing tests. macOS additionally runs the three
native gateway smoke scenarios. Windows checks the actual executable's version
and help, runs portable runtime tests, and explicitly excludes Unix-only
signal/crash/upgrade and two-process SIGTERM contention cases via `cfg(unix)`.
Docker smoke is Linux-only and remains required. These are verification jobs,
not Windows binary publication or certification. The existing Linux jobs and
release matrix remain unchanged. Platform status requires completed CI evidence.

## Four smoke scenarios

1. **Environment-only deployment:** start the real optimized gateway and
   stdio fixture against a fresh temporary SQLite database, verify startup,
   health, readiness, metrics, initialize/list/call, dashboard and
   correlated persisted cost/span, then SIGTERM and exit 0.
   `scripts/run-stability-smokes.sh 1` calls `scripts/smoke-env-only.py`.
2. **Multi-server deployment:** exercise the real gateway binary with
   independent stdio/HTTP routes, overlapping session request IDs,
   cross-route token rejection, unavailable route handling, attribution,
   logs/metrics and clean shutdown. `scripts/run-stability-smokes.sh 2`
   runs the exact existing integration tests
   `actual_binary_routes_isolated_servers_and_partial_failure` and
   `actual_binary_json_completion_logs_and_metrics_are_server_attributed`
   in `crates/mcp-lens-gateway/tests/multi_server.rs` using the release
   profile. It rejects a filter that selects zero tests.
3. **Shutdown under load:** `scripts/run-stability-smokes.sh 3` runs
   `simultaneous_hanging_stdio_and_http_calls_share_one_shutdown_grace`
   from the same integration suite three times. It verifies shared grace,
   forced nonzero exit, either cancellation response or clean connection
   drop, and two correlated persisted errors/spans. It also rejects a
   zero-test selection. In-flight call tests use isolated temp resources.
4. **Container:** `.github/workflows/docker-verify.yml` builds amd64 and
   arm64 separately on native workers. `scripts/docker-smoke.sh` requires
   image size below 100,000,000 bytes, uid/gid 65532, /healthz, /readyz
   with a mock HTTP downstream up, and the healthcheck subcommand inside
   the same running container. It does not invoke a standalone
   healthcheck without a listening gateway. Each architecture also
   undergoes the container vulnerability scan before its job can pass.

On release tags, the publication workflow again checks both local image
platforms before registry push. Stable artifacts are verified again per
the release runbook. Docker checks are not skipped because a contributor
lacks a local Docker daemon; hosted runner results are mandatory.

## Documentation and compatibility contract

- The config inventory is derived from the public serialized Config
  fields and nested structs in `crates/mcp-lens-gateway/src/config.rs`.
  `#[serde(skip)]` runtime bookkeeping is not a TOML field and is excluded.
  The check examines actual README configuration tables, not merely a
  coincidental mention somewhere else. See its `--list-fields` and
  `--list-field-types` modes.
- Endpoint coverage derives routes from gateway and UI registration; it
  checks literal HTTP route paths and the configured MCP routing pattern.
  Paths must be documented as an actual README endpoint, not guessed
  from a public URL. A new dynamic route expression unsupported by the
  parser fails rather than disappearing from coverage.
- Existing known limitation headings are compared to the base commit.
  Reviewers must also require new limitations to be documented when
  introducing constraints. The check cannot infer new limitations or
  prove the full semantic accuracy of prose.
- Applied SQLx migration filenames and bytes are immutable even in a
  major release; new migration numbers must append after all existing
  numbers. Never rewrite a migration already embedded in binaries.
- Within the same major version, all existing public serialized keys
  and their normalized Rust types must remain. New minor/patch config
  keys are additive; a newly added required key or changed default may
  still break existing files. Existing backward-compat and smoke tests
  plus human review of defaults, validation and Serde semantics are
  required; key/type comparison alone is not a complete semantic API
  compatibility check. An intentional breaking config change requires
  a new major version and migration guidance.
- Per-event costs remain signed 64-bit integer USD micro-cents:
  **1 USD = 100,000,000 micro-cents**. The guard protects the documented
  unit and existing one-dollar conversion regression assertion within
  a major version, while the Rust pricing, formatting, storage and
  smoke assertions exercise fixed/token/duration model and
  persistence behavior. Never reinterpret existing database values.
- The contract script compares against the actual PR base SHA, with
  full history checked out. On a new push branch without an earlier
  revision it verifies the current revision against itself; subsequent
  pushes compare to the previous commit. Missing nonzero base commits
  fail closed. Fixture scripts test missing document entries, added and
  removed fields/routes, type changes, migrations and unit drift.

## Supply-chain and image security

The requested policy uses the allowlist in `deny.toml`: Apache-2.0, MIT,
BSD-2-Clause, BSD-3-Clause, ISC, Unicode-3.0, Unlicense, Zlib and MPL-2.0.
Everything not explicitly allowed fails, including GPL, AGPL and SSPL.
With the pinned cargo-deny version, `unmaintained = "all"` and
`unsound = "all"` are the supported advisory policy, not the obsolete
`deny = ["unmaintained", "unsound"]` syntax. Advisories have no ignored
IDs; yanked packages fail. The old time range below 0.3.36 is banned,
multiple openssl-sys versions are denied, and external sources are
limited to crates.io (no Git registries/repositories). Other duplicate
versions are reported, not silently suppressed.

Current lock includes webpki-root-certs 1.0.12 (CDLA-Permissive-2.0),
certificate data through rustls-platform-verifier/reqwest. The exact
version-only exception is retained, not a global license expansion.
foldhash's Zlib license is now covered by the requested global allowlist.
Unused exceptions fail. Review the CDLA exception before merging; no
runtime dependency substitution is made in this change.

SBOM generation uses the locally verified Syft 1.58.0 fallback with CycloneDX 1.5
(`sbom.json`), using the
Cargo.lock cataloger, not a list of guessed package names. The
validation checks that all 318 locked packages on the current tree
(314 external, 4 workspace) appear with matching versions, external
Cargo PURLs, and valid dependency references. Counts are derived
from Cargo.lock on every run so the inventory may grow when dependencies
are legitimately added. The SBOM describes the source/workspace lock,
including target-specific and development packages; it is not a
signed attestation of a particular binary or a container filesystem
SBOM. The separate container scanner covers built image packages.
The tool installer uses pinned versions and verifies published
release checksums before extracting executables.

Trivy 0.76.2 scans the exact locally built Docker image, using its saved
platform-specific archive for the multi-platform release; it does
not scan an unrelated registry tag, rebuild after verification or
push first. The vulnerability DB is refreshed before scanning, with
HIGH,CRITICAL findings returning exit 1 including unfixed findings.
No ignore list or severity downgrade is used. A reported vulnerability
or failed scanner/DB download blocks CI; investigate/remediate rather
than hide a finding. Tool installation is verified separately; the
actual image scan must execute on the Docker-enabled hosted runners.

The container uses a digest-pinned GNU-compatible Chainguard glibc-dynamic
runtime. The initial Debian 12 image scan identified HIGH findings in
libc6 and libssl3; the Debian 13 alternative still contained
CVE-2026-146838. The selected upstream glibc-dynamic base was independently
scanned for both architectures, with zero HIGH/CRITICAL findings. The
full application image must pass the same hosted smoke and scan checks.
The builder and native GNU release targets are unchanged. Review and
retest pinned base digest updates regularly rather than overriding
the scanner to tolerate a newly reported vulnerability.

## Protecting main and release tags

The code checks are hard failures, but GitHub branch protection is what
prevents bypass on merge. In repository Settings > Rulesets, require
pull requests and the following distinct check contexts, from GitHub
Actions, for main:

- CI / rust
- CI / native-platform (macos-15-intel, x86_64-apple-darwin)
- CI / native-platform (macos-15, aarch64-apple-darwin)
- CI / native-platform (windows-2025, x86_64-pc-windows-msvc)
- CI / audit
- CI / deny
- CI / release-scripts
- CI / doc-coverage
- CI / sbom
- Docker verification / smoke (ubuntu-24.04)
- Docker verification / smoke (ubuntu-24.04-arm)

Use the actual context names displayed in a completed PR check list
(the UI may show job names without workflow prefixes). Require the
branch to be up to date, block force pushes and deletions, and avoid
routine bypass. Enforce immutable v* tags and release verification;
do not require the tag-only publication workflow on ordinary PRs.
The owner must enable these rules; a checked-in workflow does not
change repository settings. If protection or any check is missing,
not all release stability gates are in force. Only a human reviewer
merges a green PR.

# Versioning

mcp-lens follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 1.x policy

- Major releases introduce incompatible changes to the public API, MCP
  endpoints, or documented configuration.
- Minor releases add backwards-compatible features.
- Patch releases contain backwards-compatible fixes and operational hardening.

The root Cargo workspace package version is authoritative; members inherit it.
Update that version, Cargo.lock and CHANGELOG.md in a reviewed release
preparation pull request. A stable tag is exactly the workspace version
prefixed with `v` (for example, `v1.0.0`). Release candidates append
`-rcN` where `N` is one or more decimal digits (for example,
`v1.0.0-rc1`). Both forms must identify a commit on main with
successful main CI.

Tags and versioned artifacts are immutable after publication. RC tags
are throwaway verification attempts, not supported production releases;
once pushed, their names and contents must never be moved, reused, or
overwritten. An unsuccessful candidate is superseded by the next unused
RC number, not re-tagged.

A stable tag requires a green RC dry-run for that exact commit SHA:
the Release workflow, all four native binaries and their SHA256SUMS,
both container architectures, and the human acceptance checklist must
pass. The release workflow publishes a GitHub prerelease and versioned
GHCR image for the RC; a stable release rebuilds from the same commit
and is the only release that updates `latest`. Verify the stable
artifacts again after publication. Same source does not alone prove
byte-for-byte build reproducibility.

See the [release runbook](docs/release-runbook.md) for the complete
human-executed gate and [withdrawal and rollback](docs/rollback.md)
for incident procedures. A broken stable version must be marked
withdrawn and fixed with a new SemVer version (for example,
`v1.0.1`), not an overwritten tag or an invalid `v1.0.0.post1`
stable version. Never force-update a published Git or versioned image
tag.

## Historical pre-1.0 policy

The initial minor versions mapped to completed phases: 0.1.0 through 0.5.0.
That policy was not strictly applied during Phases 6-8, which were completed
while the workspace remained at 0.5.0. Version 1.0.0 consolidates the work
without inventing intermediate releases. The phase-based policy does not
apply to the 1.x series.

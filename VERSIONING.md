# Versioning

mcp-lens follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 1.x policy

- Major releases introduce incompatible changes to the public API, MCP
  endpoints, or documented configuration.
- Minor releases add backwards-compatible features.
- Patch releases contain backwards-compatible fixes and operational hardening.

The root Cargo workspace package version is authoritative; members inherit it.
Update that version, Cargo.lock and CHANGELOG.md in a reviewed release
preparation pull request. A stable release tag is the exact version prefixed
with `v` (for example, `v1.0.0`). The current release workflow rejects tags
that do not exactly match the inherited gateway package version. It builds
native Linux and macOS x86-64 and AArch64 binaries with a SHA256 checksum
manifest; it does not publish a container image.

Before tagging a stable release, verify the release workflow on a release
candidate of the same commit. Release-candidate tag support and container
publication must be added to the workflow before this procedure can be used
for 1.0.0. Never move or reuse a published release tag.

## Historical pre-1.0 policy

The initial minor versions mapped to completed phases: 0.1.0 through 0.5.0.
That policy was not strictly applied during Phases 6-8, which were completed
while the workspace remained at 0.5.0. Version 1.0.0 consolidates the work
without inventing intermediate releases. The phase-based policy does not
apply to the 1.x series.

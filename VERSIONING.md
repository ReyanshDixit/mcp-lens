# Versioning

mcp-lens follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
The initial 0.x series maps minor versions to completed project phases:
0.1.0 corresponds to Phase 1, 0.2.0 to Phase 2, and 0.3.0 to Phase 3.

Patch releases contain backwards-compatible fixes and operational hardening.
Minor releases complete a new phase or introduce backwards-compatible
functionality. Breaking changes to the MCP endpoint or documented
configuration require a major version bump, even in the 0.x series.

The version in the root Cargo workspace package metadata is authoritative.
Update it, Cargo.lock and CHANGELOG.md in the reviewed release preparation
pull request. A release tag is the exact version prefixed with `v` (for example,
`v0.3.0`). The release workflow rejects a tag that does not match the inherited
gateway package version. It publishes native Linux and macOS x86-64 and
AArch64 binaries with a SHA256 checksum manifest.

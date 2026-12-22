# Changelog

All notable changes to mcp-lens will be documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Historical 0.1.0 through 0.4.0 entries describe the merged phase milestones,
not retroactively published tags or releases. The 0.5.0 entry describes the
Phase 5 implementation; a release is published only by tagging the matching version.

## [Unreleased]

### Added

- Multi-server MCP path routing, isolated sessions, per-server readiness and shared shutdown deadline.
- TOML configuration, environment precedence, validated SQLite registry/pricing upserts, and example configuration.
- Operational HTTP health, readiness, and Prometheus metrics endpoints.
- Configurable graceful shutdown and structured JSON logging.
- Startup warning when no cost pricing model is configured.
- Dependency auditing, weekly dependency update configuration, and a multi-platform
  release workflow with SHA256 checksums.
- Non-root container packaging and operator and contributor documentation.

### Changed

- Breaking configuration validation: downstream server names must be 1-64 ASCII letters, digits, hyphens or underscores, without a leading hyphen. Rename invalid `[[servers]].name` values (or `MCP_LENS_SERVER_NAME`), update corresponding `[[pricing]].server` entries and client endpoint paths. Historical database rows are preserved; no automatic data rename is performed.
- Consolidated trace and cost event correlation and end-to-end verification.

### Fixed

- Include the routed server name in structured MCP HTTP-completion logs.
- Attempt bounded downstream probe transport cleanup even when initialization times out.
- Add regression coverage for rejected routes, multi-server metrics and simultaneous forced shutdown.

### Security

- Upgrade the SQLite dependency chain to address RUSTSEC-2026-0459 and
  disable unused chrono support to remove RUSTSEC-2026-0543.

## [0.5.0] - 2026-12-22

### Added

- Server-rendered summary, filtered call list, call detail with local trace
  hierarchy, server configuration and cost breakdown pages.
- Two storage read extensions for aggregate metrics and unique call lookup.
- Escaped Maud templates, time-range forms, pagination and UTC/USD formatting.

### Changed

- Mount dashboard on the existing listener and reject conflicting MCP paths.

## [0.4.0] - 2026-12-22

### Added

- Embedded SQLite migrations with default tenant, durable cost events,
  correlated span records, pricing models and server metadata.
- Transactional writes, cached pricing overrides, read-side queries, retention
  and a development pricing seeding command.

### Changed

- Gateway now uses the SQLite cost sink and pricing cache, and flushes
  persisted telemetry before closing the pool.

## [0.3.0] - 2026-12-22

### Added

- Token, fixed, and duration pricing in integer micro-cents.
- Downstream cost annotation parsing and caller identity attribution.
- Cost events for successful, failed, and timed-out tool calls, with sink and
  pricing source traits and in-memory implementations.

## [0.2.0] - 2026-12-22

### Added

- MCP Streamable HTTP gateway with stdio and Streamable HTTP downstream transports.
- Session-aware initialization, forwarding and downstream call timeouts.
- W3C trace context propagation and OpenTelemetry tool call spans.

## [0.1.0] - 2026-12-22

### Added

- Core, gateway, SQLite storage, and UI crates in a Cargo workspace.
- Shared package metadata, pinned Rust toolchain, CI and Apache-2.0 licensing.

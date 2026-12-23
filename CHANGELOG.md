# Changelog

All notable changes to mcp-lens will be documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Historical 0.1.0 through 0.5.0 entries describe merged milestones, not
retroactively published tags or releases. The original pre-1.0 policy mapped
minor versions to project phases, but Phases 6-8 were completed while the
workspace remained at 0.5.0. The jump to 1.0.0 consolidates that work without
inventing 0.6.0, 0.7.0, or 0.8.0 releases. A release is published only by tagging
the matching version.

## [Unreleased]

No changes are listed beyond the planned 1.0.0 release below.

## [1.0.0] - Unreleased

The version is prepared for review. No publication date is assigned until
the stable Git tag and verified release artifacts are published.

### Added

- Session-aware MCP Streamable HTTP broker with stdio and Streamable HTTP downstreams, capability negotiation, unchanged JSON-RPC errors, and configurable call timeouts.
- Per-tool-call OpenTelemetry spans, W3C trace context propagation, and correlated cost events.
- Optional client-supplied task correlation, task IDs on call details, and observed cost totals by caller and task using an append-only SQLite migration.
- Token, Fixed, and Duration pricing in integer USD micro-cents, downstream annotation precedence, and caller attribution.
- SQLite persistence for spans, cost events, server registry and pricing, with migrations, transactional writes, retention and cached pricing lookup.
- Server-rendered dashboard with summary, filtered and paginated calls, trace details, server configuration, and cost breakdowns.
- Multi-server MCP path routing, isolated sessions, per-server readiness and shared shutdown deadline.
- TOML configuration, environment precedence, validated SQLite registry/pricing upserts, and example configuration.
- Operational HTTP health, readiness, and Prometheus metrics endpoints.
- Configurable graceful shutdown and structured JSON logging.
- Startup warning when no cost pricing model is configured.
- Dependency auditing, weekly dependency update configuration, and a multi-platform
  release workflow with SHA256 checksums.
- Non-root container packaging and operator and contributor documentation.
- Provide Nginx with OAuth2 Proxy, Caddy with forward_auth and an OIDC adapter, and Traefik ForwardAuth deployment recipes.
- Add a dependency-policy CI job with deny-by-default licenses, advisory and source checks, and targeted dependency bans.

### Changed

- Breaking configuration validation: downstream server names must be 1-64 ASCII letters, digits, hyphens or underscores, without a leading hyphen. Rename invalid `[[servers]].name` values (or `MCP_LENS_SERVER_NAME`), update corresponding `[[pricing]].server` entries and client endpoint paths. Historical database rows are preserved; no automatic data rename is performed.
- Consolidated trace and cost event correlation and end-to-end verification.
- Fetch locked dependencies before frozen CI, Docker, and native release builds; document the pinned Rust toolchain and declared MSRV.
- Publish a private vulnerability-reporting guide and the release gate and rollback runbooks.

### Fixed

- Include the routed server name in structured MCP HTTP-completion logs.
- Attempt bounded downstream probe transport cleanup even when initialization times out.
- Add regression coverage for rejected routes, multi-server metrics and simultaneous forced shutdown.
- Widen aggregate monetary totals to checked i128 integers without altering stored per-call amounts or migrations.
- Verify version-matching release candidate tags and native binaries; build and smoke-test both Linux container platforms before registry publication.
- Add continuous container verification and regression coverage for historical server names and failed-call structured logs.
- Verify all four release binary filenames and SHA256 checksums, reject malformed or unexpected assets, and document the human-operated release and rollback gates.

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

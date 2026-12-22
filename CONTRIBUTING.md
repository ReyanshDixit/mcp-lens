# Contributing

## Local development

Install Rust using rustup. It will select the version, rustfmt and Clippy
components specified in rust-toolchain.toml. Install Python 3 for any
integration fixtures that spawn Python downstream processes.

From the repository root, run:

```sh
rustup show
cargo fmt --all --check
cargo clippy --all-targets --workspace --locked -- -D warnings
cargo test --all --locked
cargo build --release --workspace --locked
cargo install cargo-audit --version 0.23.0 --locked
cargo audit --deny warnings
```

Keep the root Cargo.lock committed. Keep web-server, SQLite, and UI dependencies out of core; rmcp transport
implementations belong in core. Keep core free of
product-edition conditionals. Tests should be deterministic and use no sleeps
longer than 100ms.

Security advisories block CI by default. If an advisory is unavoidable,
document the reason for an explicit advisory ID exception in
`.cargo/audit.toml` and leave it for maintainers to review. Never suppress an
entire warning category.

## Commits and pull requests

- Use concise English, imperative commit messages that describe the change,
  for example, `Add readiness checks`.
- Keep commits focused, include regression tests, and update relevant documentation.
- Avoid unnecessary comments, placeholder functions and emojis.
- Open pull requests as drafts against main. Explain the design, tradeoffs,
  limitations and test results.
- Obtain human review and passing CI before merge. Do not merge your own draft.


### SQLite query metadata

After changing schema or compile-time SQL queries, apply the embedded SQLx
migrations to a fresh scratch database, then regenerate the checked-in
`.sqlx/` metadata from the workspace root using the matching SQLx 0.9.1 CLI:

```sh
export DATABASE_URL=sqlite:///tmp/mcp-lens-prepare.db
cargo sqlx database create
cargo sqlx migrate run --source crates/mcp-lens-storage-sqlite/migrations
cargo sqlx prepare --workspace -- --all-targets
```

Review the generated metadata with the migration and test changes. Normal
builds use offline metadata and do not require a live database.

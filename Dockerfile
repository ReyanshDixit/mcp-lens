FROM rust:1.100.1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY .sqlx ./.sqlx
COPY crates ./crates
RUN cargo fetch --locked \
    && cargo build --locked --frozen --release --package mcp-lens-gateway \
    && mkdir -p /data

FROM cgr.dev/chainguard/glibc-dynamic:latest@sha256:8d154854285799e1f29d173513103a977f92d5445dd67477cda6d81c63f6042d
LABEL org.opencontainers.image.source="https://github.com/ReyanshDixit/mcp-lens"
COPY --from=build /src/target/release/mcp-lens-gateway /usr/local/bin/mcp-lens-gateway
COPY --from=build --chown=65532:65532 /data /data
WORKDIR /data
ARG MCP_LENS_PORT=8080
USER 65532:65532
ENV MCP_LENS_DB_PATH=/data/mcp-lens.db \
    MCP_LENS_BIND_ADDR=0.0.0.0 \
    MCP_LENS_PORT=${MCP_LENS_PORT}
EXPOSE ${MCP_LENS_PORT}
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 CMD ["/usr/local/bin/mcp-lens-gateway", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/mcp-lens-gateway"]

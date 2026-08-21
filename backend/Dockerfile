# syntax=docker/dockerfile:1
#
# Build context is ./backend — the cargo workspace root.
#
#   docker compose build backend
#
# The cache mounts make a code-only change a link, not a rebuild of every
# dependency. They are not portable across `docker builder prune`; that is the
# whole cost.

# ---- builder ----
FROM rust:1-slim-bookworm AS builder
WORKDIR /build
RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config libssl-dev \
 && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
# sqlx::migrate! embeds these at compile time — the binary carries the schema,
# so a deploy needs no second artifact to migrate with.
COPY migrations ./migrations
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo build --release -p api \
 && cp target/release/api /api \
 && cp target/release/issue-token /issue-token

# ---- runtime ----
FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd -r -u 10001 trazium \
 && install -d -o trazium -g trazium /var/lib/trazium/payloads
COPY --from=builder /api /usr/local/bin/trazium-api
# The bootstrap token has to come from somewhere: every other token is minted
# through POST /v1/tokens, which needs an admin token to call.
#   docker compose exec backend issue-token <org-slug>
COPY --from=builder /issue-token /usr/local/bin/issue-token
USER trazium
ENV TRAZIUM_LISTEN=0.0.0.0:8080
EXPOSE 8080
HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=6 \
  CMD curl -sf http://localhost:8080/v1/health || exit 1
ENTRYPOINT ["trazium-api"]

# Rust builder — Pennote backend (pen-server + pen-worker).
FROM rust:1.83-bookworm AS builder

WORKDIR /app
# Warm the dependency cache separately from the sources.
COPY Cargo.toml rust-toolchain.toml ./
COPY crates ./crates
RUN cargo build --release --locked || cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/pen-server /usr/local/bin/pen-server
COPY --from=builder /app/target/release/pen-worker /usr/local/bin/pen-worker
COPY migrations ./migrations
COPY deploy ./deploy

ENV PORT=3001
EXPOSE 3001

# Railway healthcheck hits /health (see railway.json).
CMD ["pen-server"]

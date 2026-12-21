# syntax=docker/dockerfile:1.7

FROM rust:1-trixie AS builder

WORKDIR /src

# Install wasm32 target and prebuilt Trunk binary (much faster than compiling from source)
RUN rustup target add wasm32-unknown-unknown && \
    ARCH=$(uname -m) && \
    if [ "$ARCH" = "aarch64" ]; then \
        TRUNK_ARCH="aarch64-unknown-linux-gnu"; \
    else \
        TRUNK_ARCH="x86_64-unknown-linux-gnu"; \
    fi && \
    curl -fsSL "https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-${TRUNK_ARCH}.tar.gz" \
        | tar -xz -C /usr/local/bin && \
    chmod +x /usr/local/bin/trunk

# Copy manifests first to cache dependency compilation
COPY Cargo.toml Cargo.lock* ./
COPY crates/shared/Cargo.toml crates/shared/Cargo.toml
COPY crates/server/Cargo.toml crates/server/Cargo.toml
COPY crates/web/Cargo.toml crates/web/Cargo.toml

# Create dummy sources for dependency pre-compilation
RUN mkdir -p crates/shared/src crates/server/src crates/web/src && \
    echo "pub fn dummy() {}" > crates/shared/src/lib.rs && \
    echo "pub fn dummy() {}" > crates/server/src/lib.rs && \
    echo "fn main() {}" > crates/server/src/main.rs && \
    echo "fn main() {}" > crates/web/src/main.rs && \
    cargo build --release -p koillection-server && \
    cargo build --release --target wasm32-unknown-unknown -p koillection-web && \
    rm -rf crates/shared/src crates/server/src crates/web/src

# Copy actual source code and migrations
COPY migrations ./migrations
COPY crates ./crates

# Touch source files so Cargo rebuilds workspace crates
RUN find crates -name "*.rs" -exec touch {} + && \
    cargo build --release -p koillection-server && \
    cd crates/web && trunk build --release

FROM debian:trixie-slim AS runtime

RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates curl && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=builder /src/target/release/koillection-server /app/koillection-server
COPY --from=builder /src/crates/web/dist /app/dist

RUN mkdir -p /app/config/jwt /uploads

ENV STATIC_DIR=/app/dist
ENV UPLOADS_DIR=/uploads
ENV FRANKENPHP_SERVER_NAME=:80

EXPOSE 80

HEALTHCHECK --interval=10s --timeout=5s --retries=5 \
    CMD curl -sf http://localhost:80/ > /dev/null || exit 1

CMD ["/app/koillection-server"]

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

ARG INSTALL_CHROMIUM=false

RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates curl git openssh-client && \
    if [ "$INSTALL_CHROMIUM" = "true" ]; then \
        apt-get install -y --no-install-recommends chromium; \
    fi && \
    rm -rf /var/lib/apt/lists/* && \
    groupadd --gid 1001 koillection && \
    useradd --no-create-home --shell /usr/sbin/nologin --uid 1001 --gid 1001 koillection

WORKDIR /app

COPY --from=builder /src/target/release/koillection-server /app/koillection-server
COPY --from=builder /src/crates/web/dist /app/dist
COPY docker/entrypoint.sh /app/entrypoint.sh

RUN chmod +x /app/entrypoint.sh && \
    ln -s /app/koillection-server /usr/local/bin/koillection-rs && \
    mkdir -p /app/config/jwt /uploads && \
    chown -R koillection:koillection /app/config /uploads

ENV STATIC_DIR=/app/dist
ENV UPLOADS_DIR=/uploads
ENV FRANKENPHP_SERVER_NAME=:80

VOLUME /uploads

EXPOSE 80

HEALTHCHECK --interval=10s --timeout=5s --retries=5 \
    CMD case "$FRANKENPHP_SERVER_NAME" in :[0-9]*) PORT="${FRANKENPHP_SERVER_NAME#:}" ;; *) PORT=80 ;; esac ; curl -sf "http://localhost:$PORT/" > /dev/null || exit 1

ENTRYPOINT ["/app/entrypoint.sh"]
CMD ["serve"]

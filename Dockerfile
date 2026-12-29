# syntax=docker/dockerfile:1.7

# "release" builds the image for production. "dev" is for tests only: it keeps its build folders
# between builds and optimises less, which makes it much faster after an edit.
ARG BUILD=release

FROM rust:1-trixie AS toolchain

WORKDIR /src

# For AVIF images: dav1d decodes them, and the encoder rav1e needs nasm on x86-64
RUN apt-get update && \
    apt-get install -y --no-install-recommends libdav1d-dev nasm && \
    rm -rf /var/lib/apt/lists/*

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

# Server and web are built in stages of their own, so that Docker builds them side by side. The
# workspace needs both crates, so in each stage an empty one stands in for the other. It has no
# dependencies: a change to the Cargo.toml of one crate then does not build the other one again.
FROM toolchain AS stand-ins

RUN for crate in server web; do \
        mkdir -p "$crate/src" && \
        echo "fn main() {}" > "$crate/src/main.rs" && \
        printf '[package]\nname = "koillection-%s"\nversion.workspace = true\nedition.workspace = true\n' "$crate" \
            > "$crate/Cargo.toml" || exit 1; \
    done

FROM toolchain AS server-src

COPY Cargo.toml Cargo.lock ./
COPY --from=stand-ins /src/web crates/web
COPY migrations ./migrations
COPY crates/shared crates/shared
COPY crates/server crates/server
# Also part of the published website of the Git export
COPY crates/web/fonts crates/web/fonts

FROM toolchain AS web-src

COPY Cargo.toml Cargo.lock ./
COPY --from=stand-ins /src/server crates/server
COPY crates/shared crates/shared
COPY crates/web crates/web

# Compile the dependencies with dummy sources first, so that source edits do not repeat it
FROM toolchain AS server-deps

COPY Cargo.toml Cargo.lock ./
COPY --from=stand-ins /src/web crates/web
COPY crates/shared/Cargo.toml crates/shared/Cargo.toml
COPY crates/server/Cargo.toml crates/server/Cargo.toml

RUN mkdir -p crates/shared/src crates/server/src && \
    echo "pub fn dummy() {}" > crates/shared/src/lib.rs && \
    echo "pub fn dummy() {}" > crates/server/src/lib.rs && \
    echo "fn main() {}" > crates/server/src/main.rs && \
    cargo build --release -p koillection-server && \
    rm -rf crates

FROM toolchain AS web-deps

COPY Cargo.toml Cargo.lock ./
COPY --from=stand-ins /src/server crates/server
COPY crates/shared/Cargo.toml crates/shared/Cargo.toml
COPY crates/web/Cargo.toml crates/web/Cargo.toml

RUN mkdir -p crates/shared/src crates/web/src && \
    echo "pub fn dummy() {}" > crates/shared/src/lib.rs && \
    echo "fn main() {}" > crates/web/src/main.rs && \
    cargo build --release --target wasm32-unknown-unknown -p koillection-web && \
    rm -rf crates

# Every build touches the sources first: cargo compares file times, and the compiled dummies and the
# kept build folders, which all branches share, can be newer than the sources
FROM server-deps AS server-release

COPY --from=server-src /src ./
RUN find crates migrations -type f -exec touch {} + && \
    cargo build --release -p koillection-server && \
    cp target/release/koillection-server /koillection-server

FROM web-deps AS web-release

COPY --from=web-src /src ./
RUN find crates -type f -exec touch {} + && \
    cd crates/web && trunk build --release

FROM server-src AS server-dev

# The kept folder also holds the downloaded crates. Server and web must not share them: Cargo's lock
# would not cover two containers.
ENV CARGO_INCREMENTAL=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_HOME=/kept/cargo CARGO_TARGET_DIR=/kept/target
RUN --mount=type=cache,id=koillection-dev-server,target=/kept,sharing=locked \
    find crates migrations -type f -exec touch {} + && \
    cargo build --release -p koillection-server && \
    cp /kept/target/release/koillection-server /koillection-server

FROM web-src AS web-dev

# XDG_CACHE_HOME keeps the tools that Trunk downloads
ENV CARGO_INCREMENTAL=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_HOME=/kept/cargo CARGO_TARGET_DIR=/kept/target \
    XDG_CACHE_HOME=/kept/cache
RUN --mount=type=cache,id=koillection-dev-web,target=/kept,sharing=locked \
    find crates -type f -exec touch {} + && \
    cd crates/web && trunk build --release

FROM server-${BUILD} AS server
FROM web-${BUILD} AS web

FROM debian:trixie-slim AS runtime

RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates curl git libdav1d7 openssh-client && \
    rm -rf /var/lib/apt/lists/* && \
    groupadd --gid 1001 koillection && \
    useradd --no-create-home --shell /usr/sbin/nologin --uid 1001 --gid 1001 koillection

WORKDIR /app

COPY --from=server /koillection-server /app/koillection-server
COPY --from=web /src/crates/web/dist /app/dist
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

# syntax=docker/dockerfile:1.7

FROM rust:1.97.1-bookworm AS rust-base

WORKDIR /workspace

COPY rust-toolchain.toml ./

FROM rust-base AS dev

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo install cargo-watch --locked

WORKDIR /workspace

CMD ["cargo", "watch", "--poll", "--why", "-w", "crates", "-w", "Cargo.toml", "-x", "run -p whio-core --bin whio-api"]

FROM rust-base AS deps

COPY Cargo.toml Cargo.lock ./
COPY crates/core/Cargo.toml ./crates/core/
COPY crates/resolver-client-generated/Cargo.toml ./crates/resolver-client-generated/
COPY crates/subsonic-types-generated/Cargo.toml ./crates/subsonic-types-generated/

RUN mkdir -p crates/core/src/bin crates/resolver-client-generated/src crates/subsonic-types-generated/src \
    && printf 'fn main() {}\n' > crates/core/src/main.rs \
    && printf 'fn main() {}\n' > crates/core/src/bin/whio-cli.rs \
    && printf 'fn main() {}\n' > crates/core/src/bin/whio-worker.rs \
    && touch crates/core/src/lib.rs crates/resolver-client-generated/src/lib.rs crates/subsonic-types-generated/src/lib.rs

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release --locked -p whio-core --bins

FROM deps AS builder

COPY crates/core/src ./crates/core/src
COPY crates/core/migrations ./crates/core/migrations
COPY crates/resolver-client-generated/src ./crates/resolver-client-generated/src
COPY crates/subsonic-types-generated/src ./crates/subsonic-types-generated/src

RUN find crates/core/src crates/resolver-client-generated/src crates/subsonic-types-generated/src -type f -exec touch {} +

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release --locked -p whio-core --bins

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install --no-install-recommends -y ffmpeg \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=builder /workspace/target/release/whio-api /usr/local/bin/whio-api
COPY --from=builder /workspace/target/release/whio-cli /usr/local/bin/whio-cli
COPY --from=builder /workspace/target/release/whio-worker /usr/local/bin/whio-worker

ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
    WHIO_BIND_ADDRESS=0.0.0.0:3000

EXPOSE 3000

USER 65532:65532

ENTRYPOINT ["/usr/local/bin/whio-api"]

FROM python:3.13-slim-bookworm AS importer

RUN apt-get update \
    && apt-get install --no-install-recommends -y ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && pip install --no-cache-dir beets==2.14.1

COPY --from=builder /workspace/target/release/whio-worker /usr/local/bin/whio-worker
COPY docker/importer/beets.yaml /etc/whio/beets.yaml

ENV HOME=/tmp \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt

USER 65532:65532

ENTRYPOINT ["/usr/local/bin/whio-worker"]

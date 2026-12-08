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

# every crate's manifest and nothing else, so dependency builds cache until a
# Cargo.toml or the lockfile changes
FROM rust-base AS manifests

COPY crates ./crates
RUN find crates -type f ! -name Cargo.toml ! -name Cargo.lock -delete \
    && find crates -type d -empty -delete

FROM rust-base AS deps

COPY Cargo.toml Cargo.lock ./
COPY --from=manifests /workspace/crates ./crates

# stub every lib and bin target so cargo can build just the dependencies
RUN for manifest in crates/*/Cargo.toml; do \
        dir="$(dirname "$manifest")"; \
        mkdir -p "$dir/src" && touch "$dir/src/lib.rs"; \
        sed -n 's/^path = "\(.*\.rs\)"$/\1/p' "$manifest" | while read -r bin; do \
            mkdir -p "$dir/$(dirname "$bin")" && printf 'fn main() {}\n' > "$dir/$bin"; \
        done; \
    done

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release --locked -p whio-core --bins

FROM deps AS builder

COPY crates ./crates

RUN find crates -type f -name '*.rs' -exec touch {} +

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

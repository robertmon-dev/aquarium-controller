FROM rust:1.99-bookworm AS build
WORKDIR /src
COPY crates/request-signing/Cargo.toml crates/request-signing/Cargo.toml
COPY crates/request-signing/src crates/request-signing/src
WORKDIR /src/crates/iron-vox
COPY crates/iron-vox/Cargo.toml .
COPY crates/iron-vox/migrations migrations
COPY crates/iron-vox/src src
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/crates/iron-vox/target/release/iron-vox /usr/local/bin/iron-vox
USER 65534:65534
ENTRYPOINT ["/usr/local/bin/iron-vox"]

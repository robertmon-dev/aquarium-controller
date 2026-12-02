FROM rust:bookworm AS build
WORKDIR /src
COPY Cargo.toml .
COPY migrations migrations
COPY src src
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/iron-vox /usr/local/bin/iron-vox
USER 65534:65534
ENTRYPOINT ["/usr/local/bin/iron-vox"]

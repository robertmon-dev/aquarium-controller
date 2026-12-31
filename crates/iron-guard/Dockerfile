FROM rust:1.99-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml .
COPY src src
RUN cargo build --release

FROM influxdb:2.7.12-alpine AS influx

FROM postgres:17.12-alpine
RUN apk add --no-cache restic ca-certificates
COPY --from=influx /usr/local/bin/influx /usr/local/bin/influx
COPY --from=build /src/target/release/iron-guard /usr/local/bin/iron-guard
ENTRYPOINT ["/usr/local/bin/iron-guard"]

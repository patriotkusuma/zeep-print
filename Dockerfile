FROM rust:1.85-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates/zeep-escpos crates/zeep-escpos
COPY crates/zeep-profiles crates/zeep-profiles
COPY crates/zeep-transport crates/zeep-transport
COPY crates/zeep-agent crates/zeep-agent
COPY crates/zeep-relay crates/zeep-relay
COPY apps/zeep-desktop apps/zeep-desktop
COPY profiles profiles
COPY assets assets
RUN cargo build --release -p zeep-relay

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/zeep-relay /usr/local/bin/zeep-relay
EXPOSE 9090
CMD ["zeep-relay", "--port", "9090"]

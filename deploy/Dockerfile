# Multi-stage build producing a minimal ~15 MB distroless image (zero OpenSSL, zero JVM/Node/Python)

FROM rust:1.85-bookworm AS builder
WORKDIR /app

# Cache dependency compilation
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY migrations ./migrations
COPY web ./web

RUN cargo build --release --locked --bin ton-payd

FROM gcr.io/distroless/cc-debian12:nonroot AS runtime
WORKDIR /var/lib/ton-payd

COPY --from=builder /app/target/release/ton-payd /usr/local/bin/ton-payd

EXPOSE 8080
ENV RUST_LOG=info,tonpay=info
ENV TONPAY_JSON_LOGS=true
ENV TONPAY_CONFIG=/etc/ton-payd/ton-payd.toml

USER nonroot:nonroot
ENTRYPOINT ["/usr/local/bin/ton-payd"]
CMD ["serve"]

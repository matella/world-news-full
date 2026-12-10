FROM rust:1.91-bookworm AS builder
WORKDIR /usr/src/app
COPY . .
RUN cargo build --release --locked --manifest-path backend/api-gateway/Cargo.toml --bin api-gateway
RUN strip target/release/api-gateway

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* && useradd -r -u 10001 app
COPY --from=builder /usr/src/app/target/release/api-gateway /usr/local/bin/api-gateway
USER app
EXPOSE 8000
HEALTHCHECK --interval=10s --timeout=3s --retries=5 CMD curl -fsS http://127.0.0.1:8000/ >/dev/null || exit 1
CMD ["/usr/local/bin/api-gateway"]

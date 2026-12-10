FROM rust:1.91-bookworm AS builder
WORKDIR /usr/src/app
COPY . .
RUN cargo build --release --locked --manifest-path backend/ai-service/Cargo.toml --bin ai-service
RUN strip target/release/ai-service

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* && useradd -r -u 10001 app
COPY --from=builder /usr/src/app/target/release/ai-service /usr/local/bin/ai-service
USER app
EXPOSE 9000
HEALTHCHECK --interval=10s --timeout=3s --retries=5 CMD curl -fsS http://127.0.0.1:9000/ >/dev/null || exit 1
CMD ["/usr/local/bin/ai-service"]

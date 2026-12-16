# syntax=docker/dockerfile:1

# Build Rust memakai cargo-chef: dependensi di-cache pada layer tersendiri,
# sehingga perubahan kode hanya membangun ulang crate aplikasi.
FROM rust:1-bookworm AS chef
RUN cargo install cargo-chef --locked
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
# Layer ini hanya berubah bila dependensi berubah.
RUN cargo chef cook --release --recipe-path recipe.json
COPY . .
RUN cargo build --release --bin darkoai-api

# Frontend dibangun terpisah agar tidak membawa toolchain Node ke image akhir.
FROM node:22-bookworm-slim AS web
WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM debian:bookworm-slim AS runtime
# libssl dibutuhkan karena klien HTTP memakai TLS bawaan sistem,
# curl dipakai oleh healthcheck di bawah.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home darkoai

WORKDIR /app
COPY --from=builder /app/target/release/darkoai-api /usr/local/bin/darkoai-api
COPY --from=web /app/frontend/dist /app/frontend/dist

ENV BIND_ADDR=0.0.0.0:8080 \
    STATIC_DIR=/app/frontend/dist \
    RUST_LOG=info

USER darkoai
EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

CMD ["darkoai-api"]

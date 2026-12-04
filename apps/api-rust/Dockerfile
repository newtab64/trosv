# ============================================================
# TROSV API (Laravel Rust) - multi-stage: cargo build -> Debian slim.
# Binary doc storage/ va database/seeders/ theo duong dan tuong doi, nen
# chay tu WORKDIR /app. Migration duoc nhung san trong binary.
# ============================================================

# ---- Build stage ----------------------------------------------------------
FROM rust:1.99-trixie AS build
WORKDIR /app
COPY . .
# Cache registry + target giua cac lan build; copy binary ra ngoai cache mount.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked && cp target/release/trosv-api /usr/local/bin/trosv-api

# ---- Runtime stage --------------------------------------------------------
FROM debian:trixie-slim
# curl cho healthcheck cua compose (giong image PHP).
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
RUN useradd --system --uid 10001 --home-dir /app trosv \
    && mkdir -p storage/app/public storage/app/private storage/logs \
    && chown -R trosv:trosv storage
COPY --from=build /usr/local/bin/trosv-api /usr/local/bin/trosv-api
COPY database ./database
USER trosv
ENV SERVER_HOST=0.0.0.0 SERVER_PORT=8000
EXPOSE 8000 8080
CMD ["trosv-api", "serve"]

# --- Builder ---
FROM rust:1.88-slim AS builder

ENV CARGO_BUILD_JOBS=2

RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
RUN mkdir src && echo "fn main() {}" > src/main.rs
RUN cargo build --release && rm -rf src

COPY . .
RUN touch src/main.rs && cargo build --release

# --- Test (cargo test, запуск через: docker build --target test) ---
FROM builder AS test
RUN cargo test --release 2>&1

# --- Runtime ---
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y ca-certificates curl && rm -rf /var/lib/apt/lists/*

RUN groupadd -g 1000 appuser && useradd -u 1000 -g 1000 -s /bin/false appuser

COPY --from=builder /app/target/release/auth /usr/local/bin/auth

USER 1000:1000

EXPOSE 8081

CMD ["auth"]

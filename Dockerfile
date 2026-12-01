# BooksCraft web edition: one small container that serves the browser app and stores the books.
#
#   docker build -t bookscraft .
#   docker run -d -p 8080:8080 -v bookscraft-data:/data \
#     -e BOOKSCRAFT_USERS="jordan:change-this-password" bookscraft
#
# See DEPLOY.md for pointing a web address at it, sign-in options and backups.

# ---- Build stage: compile the browser app (WebAssembly) and the server -------------------------
FROM rust:1-bookworm AS build
WORKDIR /src

# Must match the wasm-bindgen version pinned in Cargo.toml.
ARG WASM_BINDGEN_VERSION=0.2.127
RUN rustup target add wasm32-unknown-unknown \
 && cargo install wasm-bindgen-cli --version ${WASM_BINDGEN_VERSION} --locked

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY web ./web

RUN cargo build --release --locked --lib --target wasm32-unknown-unknown --no-default-features --features web \
 && wasm-bindgen --target web --no-typescript --out-dir web/pkg \
      target/wasm32-unknown-unknown/release/bookscraft.wasm \
 && cargo build --release --locked --no-default-features --bin bookscraft-server

# ---- Run stage ---------------------------------------------------------------------------------
FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /app --shell /usr/sbin/nologin bookscraft \
 && mkdir -p /data /app \
 && chown bookscraft:bookscraft /data
WORKDIR /app
COPY --from=build /src/target/release/bookscraft-server /usr/local/bin/bookscraft-server
COPY --from=build /src/web /app/web

ENV BOOKSCRAFT_ADDR=0.0.0.0:8080 \
    BOOKSCRAFT_DATA=/data \
    BOOKSCRAFT_WEB_DIR=/app/web
VOLUME ["/data"]
EXPOSE 8080
USER bookscraft
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD ["bookscraft-server", "--healthcheck"]
CMD ["bookscraft-server"]

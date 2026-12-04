# syntax=docker/dockerfile:1

# --- Web: install layer + cached vp/vite build ---
FROM node:24-bookworm AS web-build

WORKDIR /app

RUN corepack enable && corepack prepare pnpm@12.5.1 --activate

# Install deps with a cached pnpm store. Lockfile is copied first so the
# expensive install only re-runs when dependencies change.
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml .npmrc vite.config.ts tsconfig.base.json ./
COPY packages ./packages
COPY apps ./apps
COPY scripts ./scripts
COPY assets ./assets
COPY docs ./docs
RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=lisca-pnpm-store \
    pnpm install --frozen-lockfile --ignore-scripts

# Build the web app and its workspace dependencies through the pinned lockfile
# toolchain (no global install).
# pnpm run --filter <pkg>... resolves the transitive dependency graph from package.json.
RUN --mount=type=cache,target=/app/node_modules/.cache,id=lisca-node-cache,sharing=locked \
    pnpm run --filter @lisca/web... build

# --- Rust: cargo-chef dep layer + cached target ---
# Trixie (glibc ≥ 2.38) is required: ort prebuilt ONNX Runtime references __isoc23_* symbols.
FROM rust:1-trixie AS chef
RUN cargo install cargo-chef --locked
WORKDIR /app

FROM chef AS rust-planner
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps ./apps
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS rust-build

RUN apt-get update \
  && apt-get install -y --no-install-recommends pkg-config libssl-dev \
  && rm -rf /var/lib/apt/lists/*

COPY --from=rust-planner /app/recipe.json recipe.json
# Prepare covers the whole workspace (including the desktop Tauri member). Cook
# with -p so chef matches `cargo build -p lisca-app` and skips gdk-sys.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=lisca-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=lisca-cargo-git \
    --mount=type=cache,target=/app/target,id=lisca-cargo-target,sharing=locked \
    cargo chef cook --release --recipe-path recipe.json -p lisca-app

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps ./apps
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=lisca-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=lisca-cargo-git \
    --mount=type=cache,target=/app/target,id=lisca-cargo-target,sharing=locked \
    cargo build --release -p lisca-app \
 && cp /app/target/release/lisca-server /app/lisca-server

FROM debian:trixie-slim AS runtime

ARG PUBLIC_PORT=18767
ENV PUBLIC_PORT=${PUBLIC_PORT} \
    PORT=3000

# Fontconfig ships with the runtime so the web app can render charts and PDFs.
RUN apt-get update \
  && apt-get install -y --no-install-recommends \
    ca-certificates \
    gettext-base \
    libfontconfig1 \
    nginx \
  && rm -rf /var/lib/apt/lists/*

COPY docker/nginx.conf.template /etc/nginx/templates/default.conf.template
COPY docker/entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh

COPY --from=rust-build /app/lisca-server /usr/local/bin/lisca-server
COPY --from=web-build /app/apps/web/dist /srv/web

VOLUME ["/root/workspace", "/root/source"]
EXPOSE ${PUBLIC_PORT}

ENTRYPOINT ["/entrypoint.sh"]

# LiSCA ships one Bun + Effect fullstack host. The image builds the Rust
# Node-API addon once, installs the workspace dependencies, and runs the host
# on loopback behind the same-container nginx listener. There is no Axum
# `lisca-server` binary and no `apps/web` SPA build.

ARG BUN_VERSION=1.3.14

# --- JavaScript dependencies -------------------------------------------------
# pnpm remains the package manager (ADR-0036). The install is source-only; the
# native addon is built in the Rust stage below and copied into @lisca/native.
FROM node:24-bookworm AS js-deps

WORKDIR /app

RUN corepack enable && corepack prepare pnpm@12.5.1 --activate

COPY package.json pnpm-lock.yaml pnpm-workspace.yaml .npmrc ./
COPY packages ./packages
COPY apps ./apps
COPY scripts ./scripts
COPY assets ./assets

RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=lisca-pnpm-store \
    pnpm install --frozen-lockfile --ignore-scripts

# --- Rust Node-API addon -----------------------------------------------------
# Trixie keeps glibc >= 2.38, which the pinned ort prebuilt needs, and matches
# the runtime image below so the built addon can dlopen.
FROM rust:1-trixie AS native-build

WORKDIR /app

RUN apt-get update \
  && apt-get install -y --no-install-recommends ca-certificates pkg-config libssl-dev \
  && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps ./apps

# The Cargo target directory is a BuildKit cache mount: it is visible only for
# this RUN and is not a layer the next stage can COPY from. Copy the one output
# this image needs into an ordinary directory before the RUN ends.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=lisca-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=lisca-cargo-git \
    --mount=type=cache,target=/app/target,id=lisca-cargo-target,sharing=locked \
    cargo build --release -p lisca-napi \
  && mkdir -p /out \
  && cp /app/target/release/liblisca_napi.so /out/lisca_napi.so \
  && test -s /out/lisca_napi.so

# --- Runtime -----------------------------------------------------------------
FROM debian:trixie-slim AS runtime

ARG BUN_VERSION=1.3.14
ARG TARGETARCH=amd64
ARG PUBLIC_PORT=18767
ARG FULLSTACK_PORT=18867

ENV PUBLIC_PORT=${PUBLIC_PORT} \
    FULLSTACK_PORT=${FULLSTACK_PORT} \
    LISCA_FULLSTACK_PORT=${FULLSTACK_PORT} \
    NODE_ENV=production \
    LISCA_FS_ROOTS=/root/workspace:/root/source

# Bun is pinned. Download the official release for the target architecture so
# the runtime does not float on an image tag.
RUN apt-get update \
  && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    unzip \
    gettext-base \
    libfontconfig1 \
    nginx \
  && rm -rf /var/lib/apt/lists/* \
  && case "${TARGETARCH}" in \
       amd64) bun_arch=x64 ;; \
       arm64) bun_arch=aarch64 ;; \
       *) echo "Unsupported TARGETARCH ${TARGETARCH}" >&2; exit 1 ;; \
     esac \
  && curl -fsSL "https://github.com/oven-sh/bun/releases/download/bun-v${BUN_VERSION}/bun-linux-${bun_arch}.zip" -o /tmp/bun.zip \
  && unzip -q /tmp/bun.zip -d /tmp/bun \
  && install -m 0755 "/tmp/bun/bun-linux-${bun_arch}/bun" /usr/local/bin/bun \
  && rm -rf /tmp/bun /tmp/bun.zip \
  && bun --version

WORKDIR /app

# Workspace dependency links, the fullstack host source, and the shared product
# packages. `Bun.build` compiles the client bundle from these sources at host
# startup; the client is not a prebuilt SPA directory.
COPY --from=js-deps /app/node_modules ./node_modules
COPY --from=js-deps /app/packages ./packages
COPY --from=js-deps /app/apps/server ./apps/server
COPY --from=js-deps /app/package.json /app/pnpm-workspace.yaml /app/pnpm-lock.yaml ./
COPY --from=js-deps /app/assets/brand/favicon.ico ./assets/brand/favicon.ico
COPY --from=js-deps /app/assets/onboarding ./assets/onboarding

# The loader prefers `lisca_napi.<platform>-<arch>.node` and falls back to
# `lisca_napi.node`. Link both Linux names to the one target-arch addon so the
# same image definition works on amd64 and arm64 runners.
COPY --from=native-build /out/lisca_napi.so /app/packages/native/lisca_napi.node
RUN ln -sf lisca_napi.node /app/packages/native/lisca_napi.linux-x64.node \
  && ln -sf lisca_napi.node /app/packages/native/lisca_napi.linux-arm64.node

COPY docker/nginx.conf.template /etc/nginx/templates/default.conf.template
COPY docker/entrypoint.sh /entrypoint.sh
RUN sed -i 's/\r$//' /entrypoint.sh && chmod +x /entrypoint.sh

# Same host layout as the desktop app and the documented Docker mounts.
VOLUME ["/root/workspace", "/root/source", "/root/.lisca", "/root/.cache"]
EXPOSE ${PUBLIC_PORT}

HEALTHCHECK --interval=30s --timeout=5s --start-period=90s --retries=3 \
  CMD bun -e 'const response = await fetch("http://127.0.0.1:" + process.env.FULLSTACK_PORT + "/assay"); process.exit(response.ok || response.status === 404 ? 0 : 1)'

ENTRYPOINT ["/entrypoint.sh"]

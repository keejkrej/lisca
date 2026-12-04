# Native runtime

LiSCA ships one native runtime: a transport-free Rust core, one Node-API
adapter for the Bun + Effect fullstack, and a pure-Rust Rune desktop shell. The
decision is [ADR-0037](../adr/0037-native-delivery-cutover.md), which completes
the migration direction of [ADR-0036](../adr/0036-bun-effect-native-fullstack.md).
There is no Axum/Tauri fallback, no web SPA dist, and no OpenAPI compatibility
target.

## Boxes

| Path                        | Role                                                                                  |
| --------------------------- | ------------------------------------------------------------------------------------- |
| `crates/lisca-native`       | Transport-free core: workspace, acquisition, align, annotate, analysis, and task DTOs |
| `crates/lisca-napi`         | napi-rs adapter: every disk-touching operation is an `AsyncTask`                      |
| `packages/native`           | `@lisca/native` loader for Bun and Node (ESM + CJS), not an app                       |
| `apps/server/src/fullstack` | Bun + Effect product host with its own JSON/binary transport and `Bun.build` client   |
| `apps/desktop/rune`         | Pure-Rust Rune shell linking `lisca-native` directly                                  |
| `crates/lisca-updater`      | Signed static-feed updater and the native `lisca-sign` release signer                 |

## Seam rules

- The core owns no HTTP server or transport surface, no napi-rs types, and no
  generated wire protocol. Public types are hand-written and versioned
  (`INTERFACE_VERSION` + `*V1`/`*V2`).
- NAPI objects exist only in `crates/lisca-napi`. Add a new DTO version instead
  of changing a shipped field. `scripts/check-native-interface.ts` checks that
  generated bindings, loader exports, and the core version agree.
- The fullstack `FullstackApi` is the one product port. The Bun host serves the
  page, browser transport, frames, files, task state, and workflow routes. It
  does not call `/app/*` or mirror an OpenAPI document.
- Rune calls the core in process. Do not add FFI, HTTP, or Tauri IPC to reach
  `lisca-native`.
- The client bundle is built by `Bun.build` from the same Effect root and routes
  the server renders. There is no hand-written second DOM tree and no Vite SPA.
- The host binds `127.0.0.1` only. Docker exposes it through same-container
  nginx; do not add a wildcard Bun listener.

## Commands

```sh
pnpm native:build                 # cargo release build of lisca-napi + binding.d.ts
pnpm native:smoke                 # Node smoke, then Bun smoke (real frame + grid)
pnpm dev                          # build if needed, then Bun host on 18767
pnpm dev -- --workspace PATH      # open a specific workspace
pnpm dev:mock                     # fixture in .mock on the same host, port 18777
pnpm dev:fullstack                # Bun host on 18867
pnpm build                        # Bun.build client artifact
pnpm serve                        # Bun host on the loopback dev port
pnpm test:fullstack               # Bun tests; real addon when built
pnpm typecheck:fullstack
LISCA_REQUIRE_NATIVE=1 pnpm test:fullstack   # fail instead of skipping when the addon is absent
```

The addon is written to `packages/native/lisca_napi.<platform>-<arch>.node` and
gitignored. Set `LISCA_NATIVE_LIBRARY` to a `.node` (or a raw cargo
`.dylib`/`.so`) to override the loader.

## Docker

`docker/Dockerfile` builds `lisca-napi` in a Trixie Rust image, installs the
workspace dependencies with the pinned pnpm, and runs Bun 1.3.14 in a Trixie
runtime. The runtime contains the addon beside `packages/native/index.js`, the
fullstack source/dependencies, and nginx. Nginx listens on `PUBLIC_PORT`
(18767) and forwards everything to `127.0.0.1:18867`. There is no
`lisca-server` binary, no `apps/web/dist`, and no protocol-prefix proxy.

The documented mounts are `${LISCA_ROOT}/workspace`, `${LISCA_ROOT}/source`
(read-only), `${LISCA_ROOT}/config` at `/root/.lisca`, and
`${LISCA_ROOT}/cache` at `/root/.cache`. The on-demand Smart segment weights
stay under the config volume's model folder.

## Rune

`apps/desktop/rune` depends on `lisca-native` by path and on Rune by Git
revision. Run it with `LISCA_WORKSPACE=<folder> pnpm dev:desktop` or
`cargo run -p lisca-rune`. A debug build accepts Rune's headless `--snap
<file.png>` tooling. The root `Cargo.toml` pins Rune and every patched Rune crate
to `anomalyco/rune` revision
`a1f39c706320c8dea5d7832fb9ddd39b0a19975d`; `scripts/check-rune-pins.ts` rejects
drift and local path stand-ins.

## Release signing

`scripts/package-lisca.ts` builds the Rune binary and packages the host OS
installer. With `LISCA_UPDATER_ARTIFACTS=1`, it runs:

```sh
cargo run -p lisca-updater --bin lisca-sign -- sign <artifact> --version <product version>
```

The signer reads `TAURI_SIGNING_PRIVATE_KEY` (path, contents, or Base64 of the
contents) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. `--version` is required and
is written to the signed Minisign trusted comment, so the updater can reject a
valid older artifact replayed under a newer feed. It writes the same Base64
Minisign `.sig` the static feed has always used. The public key remains
`crates/lisca-updater::config::PUBLIC_KEY` and
`apps/desktop/product.json`. Generated-key signing tests run locally without a
release secret.

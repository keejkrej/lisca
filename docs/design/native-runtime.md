# Native runtime slice

LiSCA's native vertical slice moves one real workflow — open a workspace, inspect an acquisition, load a frame, preview the micropattern grid — onto a transport-free Rust core with three consumers. The decision is [ADR-0036](../adr/0036-bun-effect-native-fullstack.md). This page is the working map for it; the legacy Axum/Tauri paths remain the fallback.

## Boxes

| Path                                    | Role                                                                                            |
| --------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `crates/lisca-native`                   | Transport-free core: `NativeInterface`, `Workspace`/`Acquisition` handles, `*V1` DTOs           |
| `crates/lisca-napi`                     | napi-rs adapter: every disk-touching operation (workspace, scan, frame, grid) is an `AsyncTask` |
| `packages/native`                       | `@lisca/native` loader for Bun and Node (ESM + CJS), not an app                                 |
| `apps/server/src/fullstack`             | Bun + Effect SSR page with its own JSON/binary transport, isolated at `/native-fullstack`       |
| `apps/desktop/rune`                     | Pure-Rust Rune shell linking `lisca-native` directly                                            |
| `apps/server` (Axum), `apps/web`, Tauri | Legacy fallback, still shipping; not migrated by this slice                                     |

## Seam rules

- The core owns no HTTP server or transport surface, no napi-rs types, and no generated wire protocol. Public types are hand-written and versioned (`INTERFACE_VERSION` + `*V1`). It reuses the `lisca` kernels; that shared crate still links the legacy app dependencies, so "transport-free" is about this module's surface, not a dependency-pruned build.
- NAPI objects exist only in `crates/lisca-napi`. Add a `V2` DTO instead of changing a `V1` field.
- The fullstack `WorkspaceReader` is the one port. `layerNative` calls the addon; `layerHttp` speaks the slice's own transport. The page never calls `/app/*`.
- Rune calls the core in process. Do not add FFI, HTTP, or Tauri IPC to reach `lisca-native`.
- The slice is SSR-only: no hydration, no client bundle, no packaging, no updater change. CI and docs must not imply otherwise.

## Commands

```sh
pnpm native:build                 # cargo release build of lisca-napi + binding.d.ts
pnpm native:smoke                 # Node smoke, then Bun smoke (real frame + grid)
pnpm dev:fullstack                # Bun host on 18867
pnpm test:fullstack               # Bun tests; requires the built addon for real coverage
pnpm typecheck:fullstack
LISCA_REQUIRE_NATIVE=1 pnpm test:fullstack   # fail instead of skipping when the addon is absent
```

The addon is written to `packages/native/lisca_napi.<platform>-<arch>.node` and gitignored. Set `LISCA_NATIVE_LIBRARY` to a `.node` (or a raw cargo `.dylib`/`.so`) to override the loader.

## Rune

`apps/desktop/rune` depends on `lisca-native` by path (a workspace crate) and on Rune by Git revision. Run it with `LISCA_WORKSPACE=<folder> cargo run -p lisca-rune`; a debug build also supports Rune's headless `--snap <file.png>` tooling. The root `Cargo.toml` pins Rune and every patched Rune crate to `anomalyco/rune` revision `a1f39c706320c8dea5d7832fb9ddd39b0a19975d`; `scripts/check-rune-pins.ts` rejects drift and local path stand-ins.

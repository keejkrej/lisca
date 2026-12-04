# ADR-0036: Bun + Effect fullstack and Node-API over a transport-free Rust native core

- **Status:** accepted
- **Date:** 2026-12-04
- **Related:** [ADR-0033](0033-effect-ui-frontend.md), [ADR-0035](0035-one-lisca-app.md)
- **Amended by:** [ADR-0037](0037-native-delivery-cutover.md) removes the Axum/Tauri fallback, the OpenAPI compatibility target, and the "slice only" delivery caveat. The core stack decision below still stands.

## Decision

The user fixed the native runtime stack for LiSCA: **Bun + Effect fullstack + napi-rs + Rust**, with a pure-Rust **Rune** desktop shell. This ADR records that choice and the seams it creates. It is a migration direction, not a claim that the legacy adapters are gone.

- One Rust crate, `crates/lisca-native`, owns the coarse native operations behind `NativeInterface`: `open_workspace`, `inspect_source`, `load_frame`, and `detect_grid`. It owns no HTTP server or transport surface, exposes no napi-rs types, and does not depend on the app's generated wire protocol. It reuses the `lisca` crate's scientific kernels; that shared crate still links the legacy app's dependencies, so "transport-free" describes this module's surface, not a dependency-pruned build.
- `crates/lisca-napi` is a thin Node-API adapter over that interface. It translates NAPI objects to the core's hand-written, versioned `*V1` DTOs and back. NAPI types stop at the adapter boundary and never become core types.
- `packages/native` is a package **adaptor**, not a fourth app. It loads the locally built addon from Bun and Node through the same artifact.
- `apps/server/src/fullstack` is a Bun host. It renders Effect UI through `layerHttp`/`HtmlServer` and reads workspaces through `@lisca/native`. It has its own browser JSON/binary transport and never calls the Axum `/app/*` API.
- `apps/desktop/rune` links `lisca-native` directly as a Rust dependency. No FFI, no HTTP, and no Tauri IPC sits between the window and the core.

The DTOs are the contract: bump `INTERFACE_VERSION` and add a `V2` type instead of changing a field in place.

## Drilling split

| Layer                            | Owns                                                                                                |
| -------------------------------- | --------------------------------------------------------------------------------------------------- |
| Rust (`lisca`, `lisca-native`)   | Scientific computation, workspace/assay invariants, stage semantics, and source decoding            |
| Bun + Effect (`fullstack`)       | Generic web and filesystem/product state, rendering, query execution, and browser transport         |
| Rune (`apps/desktop/rune`)       | The native window and direct in-process calls to `lisca-native`; it does not duplicate core reading |
| Tauri (`apps/desktop/src-tauri`) | The shipping fallback shell until the Rune slice reaches parity                                     |

Rust owns answers that must stay identical across consumers. Bun/Effect owns HTTP, rendering, and product state that are not scientific invariants. The native core does not re-derive assay science, and the TypeScript layers do not re-derive workspace layout or `assay.json` parsing.

There is **no Effect↔Rust HTTP or OpenAPI compatibility target**. The fullstack transport carries only what its page reads; it is not a mirror of the Rust OpenAPI document, and the slice does not promise wire compatibility with the Axum API. The Axum API remains the legacy app surface.

## Migration and fallback

- `apps/web`, the Axum `apps/server` handlers, the Tauri shell, and the existing release/updater path keep working. They are the **fallback pending parity**, not a permanent split of ownership.
- This slice is SSR-only. It has no hydration entry, no browser `@effect/ui` mount, no Commands/Subscriptions, and no client bundle. `apps/web` is not migrated.
- This slice does **not** package or ship desktop installers, does **not** change the updater feed, and does **not** claim Rune is the released desktop renderer. `pnpm dist` and the existing Tauri release remain the shipping path.
- The native fullstack host is isolated on its own port and route prefix (`/native-fullstack`). It must not be wired into the Axum router as part of this migration step.
- The Bun decision is a runtime decision. pnpm remains the package manager for the repository.

## Pins

Rune is consumed from `https://github.com/anomalyco/rune` at revision `a1f39c706320c8dea5d7832fb9ddd39b0a19975d`. Every Rune Git dependency and every vendored Rune patch in the root `Cargo.toml` must name that same repository and revision; `scripts/check-rune-pins.ts` fails otherwise.

Local `path` dependencies to a Rune checkout are forbidden in active guidance and in the root manifest. Active guidance must not introduce `mlua` or depend on OpenCode. The Rune patches stay explicit so a future Rune bump is one reviewed revision change, not an untracked local tree.

## Consequences

- `@lisca/native` is an adapter package under `packages/`, not an app. Root app membership stays `apps/{web,server,desktop}`.
- The native addon artifact is built locally and gitignored; no prebuilt registry or optional-dependency download is introduced.
- CI builds the addon, runs Node and Bun smoke tests against real frames/grid detection, and runs the Bun fullstack suite with the real addon. A missing addon fails CI (`LISCA_REQUIRE_NATIVE=1`), it does not skip silently.
- Rust tests cover the core and the Rune shell when the platform can build and run them. Headless rendering is proven on a developer machine, not claimed for display-only CI environments.
- Legacy adapters stay until parity is demonstrated stage by stage. Removing them is a separate decision.

## Looks like a bug when

- The core crate (or its public DTOs) depends on napi-rs, Axum, HTTP, or generated protocol types.
- The fullstack slice calls `/app/*` or presents its transport as API-compatible with the Axum server.
- A doc claims the fullstack slice is hydrated, packaged, or shipped through the updater, or that Rune has replaced Tauri.
- A Rune Git entry points at a local path or a revision other than the one above.
- A new active reference adopts `mlua` or OpenCode as a dependency of this stack.
- `packages/native` is described as a fourth product app rather than an adapter package.

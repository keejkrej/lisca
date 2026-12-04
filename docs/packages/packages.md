# Packages monorepo layout

Shared libraries under `packages/*`. Apps import these via workspace protocol (`workspace:*`); prefer package subpaths over deep relative imports.

## Package map

| Package                | Role                                                                                                                                                        |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `@lisca/contracts`     | Wire + on-disk assay schemas (Effect Schema). Subpath `@lisca/contracts/assay` for wizard/UI assay types.                                                   |
| `@lisca/utils`         | Framework-free client logic: imaging helpers, storage adapters, annotation tools, shortcuts, task-center and picker models.                                 |
| `@lisca/client`        | Effect runtime, HTTP/WS ports, session hooks, app assay JSON helpers, Effect Atom query layers.                                                             |
| `@lisca/analysis`      | Pure LiSCA results model: Rust PNG plot catalog, sectioning, and assay constants.                                                                           |
| `@lisca/fixtures`      | On-disk sample sources and half-finished workspaces for e2e / agent tests (`pnpm run fixture:workspace`).                                                   |
| `@lisca/design-tokens` | Canonical colors, type, radius, and stage geometry. `pnpm --filter @lisca/design-tokens generate` writes `generated/variables.css`.                         |
| `@lisca/ui-headless`   | UI-coupled non-DOM state and interaction logic, plus the structural types and policies that directly support those modules.                                 |
| `@lisca/ui`            | LiSCA-owned Effect UI controls (`@lisca/ui/primitives`, `@lisca/ui/button`), shared patterns (`@lisca/ui/patterns`), and the app shell (`@lisca/ui/shell`). |
| `@lisca/instrument`    | Align, annotate, canvas, contrast, host, navigation, and task-center UI. Public entry is `@lisca/instrument`.                                               |
| `@lisca/web-app`       | Shared Effect UI product pages, fullstack browser/server seams, CSS entry, and host operations.                                                             |
| `@lisca/smart`         | Browser ML via transformers.js: `./segment` (SAM masks), `./segment/browser` (hook), `./exclude/browser` (ResNet smart exclusion).                          |

The LiSCA runtime lives in `apps/server/src/fullstack` (Bun + Effect host), `apps/desktop/rune` (Rune shell), and `packages/native` (`@lisca/native` addon loader). There is no web SPA app package.

## `@lisca/contracts` boundaries

- **`@lisca/contracts`** — browser-transport wire types from `src/schema/`, assay on-disk schema from `assay.schema.ts`, decode helpers.
- **`@lisca/contracts/assay`** — Wizard and app UI assay types (`ASSAY_TYPE`, the `*BasicInfoStep*` and `*AssayJson` types, folder-source presets). Not part of the wire protocol.

Do not import wizard types from the root contracts entry; use `/assay`.

## `@lisca/client` layout

```
packages/client/src/
  infra/          runtime, bootstrap, api-client, desktop, errors
  session/        align-session, annotate sessions, crop-status, progress-poll
  hooks/          use-align-state-core, use-annotate-state-core
  app/            app-assay-json
  ports/          app, host, analysis
  atoms/          Effect Atom UI state + query atoms
```

Public import paths (`@lisca/client/runtime`, `@lisca/client/align-session`, etc.) are stable; only internal file paths changed.

## `@lisca/analysis` layout

Mirrors Rust `analysis/assays/<name>/`:

```
packages/analysis/src/
  shared/           plots.ts (PNG catalog, sections, assay inference)
  assays/
    transfection/catalog.ts
    killing/catalog.ts
```

LiSCA owns runtime-coupled analysis presentation in the shared
`@lisca/web-app` pages and the Bun fullstack host.

## `@lisca/fixtures`

On-disk sample sources and half-finished workspaces for e2e / agent tests.

```
pnpm run fixture:workspace -- --assay transfection --stage cropped --out /tmp/tf
```

See `packages/fixtures/README.md`.

## `@lisca/utils` modules

| Module                   | Contents                                                             |
| ------------------------ | -------------------------------------------------------------------- |
| `storage.ts`             | Browser storage defaults, configurable adapters, JSON read/write     |
| `app-id.ts`              | `LiscaAppId` (the LiSCA app)                                         |
| `frame.ts`               | `FrameResult`, `PixelArray`, decode/normalize contrast               |
| `align-grid.ts`          | Grid geometry, wheel/pointer gestures, persistence                   |
| `annotate.ts`            | Mask helpers, bbox CSV export                                        |
| `annotation-tools.ts`    | Annotation tool ids, families, grid definitions, capability helpers  |
| `task-center.ts`         | Framework-free task-center gateway types, reconciliation, derivation |
| `work-session-picker.ts` | Work-session picker models and display derivation                    |
| `host.ts`                | Host file-picker mode and operation types                            |
| `shortcuts.ts`           | Keyboard shortcut types and matching                                 |
| `crop-status.ts`         | `isDoneCropStatus`                                                   |

Barrel: `@lisca/utils` re-exports all modules.

## UI type re-exports

Apps should import UI-facing types re-exported by `@lisca/instrument`, such as `AnnotationMode`, `HostFilePickerMode`, and `cropConfirmCopy`. Framework-free APIs that are not UI component contracts come from `@lisca/utils`; apps should not reach into `@lisca/ui-headless/*` for them.

Examples: `AnnotationMode`, `HostFilePickerMode`, `cropConfirmCopy`.

## Removed / merged

- **`browser-frame`** and **`@lisca/web-demo`** — removed with the browser demos.
- **`studio-result`** — renamed to `@lisca/analysis`.
- **`segmentation`** — renamed to `@lisca/smart` (`segment` + `exclude` subpaths).
- **`@lisca/storage`** — folded into `@lisca/utils/storage.ts`; adapter injection remains available from the utils barrel.

## Verification

`pnpm run lint` (oxlint via `vp lint`) enforces public package subpaths, the contracts assay/UI subpath, UI feature-domain isolation, the shared-package-to-app direction, and workspace dependency declarations. The local `lisca-boundaries/imports` rule reads each workspace manifest and accepts declarations from dependencies, dev dependencies, optional dependencies, or peer dependencies.

```sh
pnpm install
pnpm run lint
pnpm run typecheck
pnpm run check:contracts
```

After schema changes, run `pnpm run check:contracts` and `cargo test -p lisca` as documented in [contracts.md](./contracts.md).

# Design architecture

LiSCA keeps one visual language and one product app. This is the ownership map for that split. The visual rules are in [language.md](./language.md) and [`DESIGN.md`](../../DESIGN.md).

LiSCA owns its components and uses [Effect UI](https://ui.effect.website/) (`@effect/ui` and `@effect/ui-kit`) for rendering, state, routing, and interaction behavior. Use `@effect/ui/html` builders for presentation and `@effect/ui-kit` primitives for focus, selection, popups, dialogs, sliders, and keyboard interaction. Icons live in `@lisca/ui/icons` backed by `@phosphor-icons/core` SVG paths. Components are maintained directly in this repository; there is no JSX compiler and no component registry to refresh. See [ADR-0033](../adr/0033-effect-ui-frontend.md). There is no React Native, Vue, or Svelte app in this repo, so there is no `ui-native`, `ui-vue`, or `ui-svelte` package. There is no runtime generative UI catalog.

## Application

| Path                        | Package          | Owns                                                                        |
| --------------------------- | ---------------- | --------------------------------------------------------------------------- |
| `apps/server/src/fullstack` | `@lisca/server`  | Bun + Effect product host, browser transport, tasks, and `Bun.build` client |
| `apps/desktop/rune`         | `lisca-rune`     | Pure-Rust Rune window and in-process `lisca-native` calls                   |
| `apps/desktop`              | `@lisca/desktop` | Release identity, Rune packaging, and the native updater                    |
| `packages/native`           | `@lisca/native`  | Bun/Node loader for the locally built Node-API addon (adapter, not an app)  |

The analysis crate and the `lisca-analyze` and `lisca-crop` binaries stay in `lisca`. Other shared crates stay in `crates/`.

### Desktop and web stages

The Rune window draws its own controls in Rust. The browser renders the stages in
`packages/web-app/src/fullstack` with Effect UI. Sharing `lisca-native` keeps the
workspace operations in common, but each client decides when to show a frame,
enable a button, or prompt about unsaved edits.

The workflow follows [SolidJS Studio](https://github.com/keejkrej/lisca/tree/441d7182/apps/studio/web/src)
and the [Effect UI app on Tauri](https://github.com/keejkrej/lisca/tree/e26afb70/apps/web/src).
The left navigation uses the current LiSCA layout.

| Stage    | Right panel and workspace behavior                                                                                                                              |
| -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Assay    | Open an existing assay or start a new one in Metadata.                                                                                                          |
| Metadata | Edit the source, output and samples in the main view. Save commits the draft.                                                                                   |
| Align    | Use the saved source. Square supports different spacing on each axis. Hex is the other grid. Expert adds Position, Z, Geometry and Drift.                       |
| Annotate | Read cropped ROIs from the assay. Classification and Segmentation share labels and actions. Segmentation adds tools and brush controls. Analyze starts the run. |
| Analysis | Show the run and its plots. View switches available plot sections. Save PDF exports all available plot sections.                                                |

With no assay, keep the stage controls visible and inactive, and put guidance in
the center. Missing data points to Metadata, missing crops to Align, and a lack of
plots to Annotate. Align and Annotate use the current assay throughout.

The same fixture shows [Align with a saved grid](./assets/rune-align-grid.png)
and [Annotate before cropping](./assets/rune-annotate-before-crop.png) in Rune.
In the web app, the [trace inspector](./assets/trace-inspector.png) shows the
measured signal even when a fit fails. Select a point, then use the link to
open its source frame in Annotate.

The Rune window tests in `apps/desktop/rune/src/tests.rs` and the hydration and
placeholder tests in `packages/web-app/test` cover these transitions. Check both
when changing a stage.

### Native runtime

The native runtime has its own map: [native-runtime.md](./native-runtime.md).
`crates/lisca-native` is the transport-free core, `crates/lisca-napi` is the one
Node-API boundary, `apps/server/src/fullstack` is the Bun host, and
`apps/desktop/rune` consumes the core directly. `crates/lisca-updater` owns the
signed feed and the native `lisca-sign` release signer. There is no Axum/Tauri
fallback, no web SPA build, and no OpenAPI compatibility target. See
[ADR-0037](../adr/0037-native-delivery-cutover.md).

## Layers

| Layer      | Package                              | Owns                                                                         | Does not own                     |
| ---------- | ------------------------------------ | ---------------------------------------------------------------------------- | -------------------------------- |
| Tokens     | `@lisca/design-tokens`               | Reference colors, semantic roles, brand, radius, type, stage geometry        | Components, product workflows    |
| Behavior   | `@lisca/ui-headless`, `@lisca/utils` | Framework-free interaction state and domain models                           | DOM, brand styling               |
| Primitives | `@lisca/ui` `src/components/ui`      | LiSCA-owned controls wrapping `@effect/ui-kit` and `@effect/ui/html`         | Fetching, routing, assay rules   |
| Patterns   | `@lisca/ui/patterns`                 | Recurring presentation: rails, sections, dialogs, path fields, state toggles | Workspace data                   |
| Shell      | `@lisca/ui/shell`                    | `AppShell`, stage frame, navbar, theme, server and workspace providers       | Align or annotate workflows      |
| Feature UI | `@lisca/instrument`                  | Align, annotate, contrast, navigation, host pickers, task center             | A second button or spacing scale |

The primitives live in `packages/ui/src/components/ui`. Maintain them directly and test the behavior their public interfaces promise. Read `packages/ui/node_modules/@effect/ui/AGENTS.md` before changing Effect UI components or controls. `@effect/ui-devtools` is wired in development builds via `@lisca/web-app`.

## Public imports

```ts
import { Button } from "@lisca/ui/button";
import { cn } from "@lisca/ui/cn";
import { Icon } from "@lisca/ui/icons";
import { Button, Field } from "@lisca/ui/primitives";
import { PanelSection, RailSidebar, StateToggleIndicator } from "@lisca/ui/patterns";
import { AppShell, ShellNavbar } from "@lisca/ui/shell";
import { AlignCanvas, TaskCenter } from "@lisca/instrument";
```

`@lisca/ui/button` is the focused primitive path. `@lisca/ui/cn` is the classname helper. `@lisca/ui/primitives` is the catalog barrel. Application code renders `Button`. `buttonVariants`, `fieldVariants`, and `toggleVariants` stay available to `@lisca/ui` and `@lisca/instrument` when a non-button element must carry the control's styles.

## Dependency direction

Feature UI may import patterns, primitives, shell, headless state, utils, and contracts. The shell may import patterns and primitives. Primitives may import tokens. Tokens import nothing from the product. `@lisca/ui` does not import `@lisca/instrument`.

Inside `@lisca/instrument`, `align` and `annotate` may import `canvas`. Other feature domains do not import each other. Do not import `@lisca/instrument` or the `@lisca/ui` root barrel from a feature domain.

`pnpm run lint` enforces these rules with `lisca-boundaries/imports`.

## Tokens

`packages/design-tokens/src/tokens.ts` is the only hand-edited color, radius, type, and stage-geometry source. `pnpm --filter @lisca/design-tokens generate` writes `generated/variables.css`. The package test fails when that file is stale. `@lisca/ui/theme.css` imports the generated file and keeps component classes only.

Stage geometry utilities are `w-rail`, `h-topbar`, `w-rail-content`, and `ml-rail-inset`.

## Decision sequence

1. Reuse a primitive, pattern, or instrument component.
2. Compose approved controls in the app.
3. Add a shared pattern only when the same presentation rule already appears in more than one product surface.
4. Extend the owned primitive or compose `@effect/ui-kit` behaviors, with a short note in `docs/design/language.md` when the variant is new. Verify keyboard, focus, dismissal, and visual states.

## Checks

- `pnpm --filter @lisca/design-tokens test` checks generated CSS.
- `pnpm --filter @lisca/ui test` and `pnpm --filter @lisca/instrument test` cover shell and feature behavior.
- `pnpm run lint` covers import direction.
- `packages/web-app/app.css` `@source`s `@lisca/ui` and `@lisca/instrument`. Tailwind scans that file's directory and each app's Vite root, and it skips `node_modules`, so instrument utilities are invisible unless listed. `scripts/tailwind-sources.test.ts` fails when a rail class drops out of the scan.

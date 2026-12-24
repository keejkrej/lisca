# Repository Guidelines

## What this repo is

LiSCA is live-cell single-cell analysis for time-lapse microscopy on micropattern arrays. An acquisition (ND2, CZI, or a templated image folder) becomes one workspace: pattern alignment, ROI crops, annotations, and per-cell assay results.

This repository is the product monorepo for LiSCA, one app (Bun + Effect fullstack and a pure-Rust Rune desktop). Assay setup, Metadata, Align, Annotate, and Analysis are stages in that app. GitHub Releases ship LiSCA from `lisca-v*` tags. Assay definitions and kernels live in the sibling repositories below. This repo schedules the work, owns the workspace layout, and renders figures.

Human install and run steps are in `README.md`. Domain language is in `CONTEXT.md`. Decisions are in `docs/adr/`.

## Related repositories

Open the sibling that owns the behavior under change. Cite these by GitHub URL.

| When                                                                           | Repository                                                                                                                           |
| ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ |
| Transfection segment, traces, AUC, fit, plots, or Python/Rust parity           | [lisca-transfection-assay](https://github.com/keejkrej/lisca-transfection-assay) (Python `transfection`, crate `lisca-transfection`) |
| Death-reporter fluorescence, fluorescent engagement, or the killing classifier | [lisca-killing-assay](https://github.com/keejkrej/lisca-killing-assay) (crate `lisca-killing`)                                       |
| LNP binding spot detection, tables, workbooks, or trace plots                  | [lisca-binding-assay](https://github.com/keejkrej/lisca-binding-assay) (crate `lisca-binding`)                                       |
| Figure layout, axes, or PNG/SVG/PDF export                                     | [mplot-rs](https://github.com/keejkrej/mplot-rs) (crate `mplot`)                                                                     |
| Zeiss CZI reads                                                                | [czi-rs](https://github.com/keejkrej/czi-rs) (crate `czi`)                                                                           |
| Nikon ND2 reads                                                                | [nd2-rs](https://github.com/keejkrej/nd2-rs) (crate `nd2`)                                                                           |
| Array, signal, image, or classical ML primitives in Rust                       | [marray-rs](https://github.com/keejkrej/marray-rs) (crate `marray`)                                                                  |
| LNP / fluorescent-particle spot detection and Gaussian fitting                 | [picasso-rs](https://github.com/keejkrej/picasso-rs) (crate `picasso`)                                                               |

`Cargo.toml` and `python/pyproject.toml` pin `lisca-transfection-assay` and `lisca-killing-assay`; `Cargo.toml` also pins `lisca-binding-assay`, `marray-rs`, `czi-rs`, and `nd2-rs`. When an assay has both a Cargo pin and a Python pin, keep them on the same commit.

## Install

Node.js 24, Bun 1.3.14, and pnpm 12.5.1 (`.mise.toml` and `package.json` `packageManager`), plus stable Rust. Python work uses `uv` and Python 3.11+ from `python/`.

```sh
pnpm install
cd python && uv sync --extra crop
```

`uv sync --extra analysis` installs the transfection package. `uv sync --group train` installs the training stack. Linux Rune and fontconfig packages are the `apt-get` step in `.github/workflows/checks.yml`; there are no GTK/WebKit dependencies.

## Use

```sh
pnpm dev             # Bun fullstack host on 127.0.0.1:18767
pnpm dev:mock        # same host on 18777 with a fixture workspace open
pnpm dev:desktop     # pure-Rust Rune desktop shell
pnpm serve           # Bun fullstack host on the loopback dev port
pnpm build           # Bun.build client bundle
pnpm dist            # LiSCA desktop installer
pnpm fixture:workspace -- --assay transfection --stage cropped --out ./tf-analyze
```

`pnpm dev:mock` materializes `@lisca/fixtures` into `.mock/` and opens that run on the real Bun fullstack host (ADR-0010). It is not a demo package. `pnpm dev` does not load the fixture. The host binds loopback only; Docker's nginx listener is the LAN path, not a Bun wildcard bind.

```sh
cargo run -p lisca --bin lisca-analyze -- pipeline WORKSPACE
cargo run -p lisca --bin lisca-analyze -- killing-death-reporter WORKSPACE
cargo run -p lisca --bin lisca-analyze -- killing-engagement WORKSPACE
cargo run -p lisca --bin lisca-analyze -- lnp-binding WORKSPACE
cargo run -p lisca --bin lisca-crop --no-default-features -- --workspace WORKSPACE --source SOURCE.nd2
cd python && uv run lisca crop --workspace WORKSPACE --source SOURCE.nd2 --positions 0,1,2
```

Transfection stage names match `lisca-transfection`. Killing commands take a workspace path and require `assay.json` type `killing-death-reporter` or `killing-engagement`. `lnp-binding` takes a workspace path and requires type `lnp-binding` (dispatched to `lisca-binding`). Classifier predict, clean, and the kill curve stay in `lisca-killing-assay`; `lisca-analyze` runs the measurement commands above. Analysis layout: `docs/analysis/analysis.md`.

## Project structure

The one product app is the Bun + Effect fullstack host in `apps/server/src/fullstack` plus the pure-Rust Rune shell in `apps/desktop/rune`. Assay, Metadata, Align, Annotate, and Analysis are stages in the shared `@lisca/web-app` product. Shared TypeScript belongs in `packages/`: contracts and schemas in `contracts`, client I/O in `client`, reusable logic in `utils` and `ui-headless`, visual tokens in `design-tokens`, LiSCA-owned controls built with `@effect/ui` and `@effect/ui-kit`, patterns, and the app shell in `ui`, align, annotate, and task-center UI in `instrument`, and the addon loader in `native`. The ownership map is `docs/design/architecture.md`. Rust libraries are in `crates/`: `lisca-native` is the transport-free core, `lisca-napi` the Node-API adapter, `lisca-runtime` the task/runtime host, `lisca-control` the native control register, and `lisca-updater` the signed feed plus native `lisca-sign`. Python utilities, ROI crop (`lisca.services.crop`), and training code are in `python/`. Canonical Jupyter notebooks for Hub and zip users live under `notebooks/` (independent SemVer; tags `notebooks-v*`). Keep documentation in the matching `docs/<domain>/` directory. The user-facing manual is `docs/manual/` (MkDocs Material, GitHub Pages); do not replace that folder with developer notes, and do not publish ADRs through `mkdocs.yml`. Product model metadata (Smart segment, downloaded on demand into the user config cache) belongs in `models/`. Shared brand assets belong in `assets/brand/`. Assay weights belong on Hugging Face or in the assay repository. See `models/README.md`.

Wire types are Effect Schemas in `packages/contracts`. After a schema change, run `pnpm run check:contracts` and `cargo test -p lisca`; Rust DTOs are hand-written `*V1`/`*V2` types, not generated.

### Native runtime slice

The native runtime is the product runtime: no Axum/Tauri fallback and no OpenAPI compatibility target. `crates/lisca-native` is the transport-free core, `crates/lisca-napi` is the one Node-API adapter, `packages/native` is an adapter package (not an app), `apps/server/src/fullstack` is the Bun product host, and `apps/desktop/rune` consumes the core directly. Read `docs/design/native-runtime.md` and [ADR-0037](docs/adr/0037-native-delivery-cutover.md) before changing those seams. Rune is pinned to `anomalyco/rune` revision `a1f39c706320c8dea5d7832fb9ddd39b0a19975d`; local path dependence on Rune is forbidden and `scripts/check-rune-pins.ts` enforces the pins.

## Build, test, and development commands

JavaScript workspace tasks are plain `pnpm run` scripts. Bun runs the fullstack host and dev launchers; Vite+ `vp` remains the lint, format, and Vitest runner for repository checks (`vite-plus/core` is the `vite` catalog alias).

- `pnpm run build` writes the Bun fullstack client bundle. It does not build the removed Vite SPA.
- `pnpm run check` runs lint, TypeScript, the native-interface invariant, Rust check and Clippy, and workspace tests.
- `pnpm run fmt` formats supported files. `pnpm run fmt:check` verifies formatting.
- GitHub Actions `Checks` runs `pnpm run fmt:check` and `pnpm run check` on pull requests and `main`. Copilot reviews every non-draft pull request (repository ruleset). Review guidance is in `.github/copilot-instructions.md`.
- A `lisca-v*` tag publishes LiSCA. Linux ships an AppImage, not a deb. `scripts/get-lisca.sh` and `scripts/get-lisca.ps1` install the latest release. The manual `Desktop build` workflow uploads an Actions artifact and stops there. The `release-jupyternotebook` workflow publishes `lisca-notebooks-X.Y.Z.zip` and tags `notebooks-v*`. Procedure: `docs/agents/releases.md`.
- `cargo test --workspace` runs Rust tests. The analysis crate and CLI binary tests stay in `cargo test -p lisca`; updater/signing tests are `cargo test -p lisca-updater`.
- `pnpm native:build` builds the Node-API addon; `pnpm native:smoke` runs the Node and Bun smoke tests; `pnpm dev:fullstack`, `pnpm test:fullstack`, and `pnpm typecheck:fullstack` run the Bun host. `pnpm test:rust` runs `cargo test --workspace`.
- `cd python && uv run pytest` runs the Python suite.

## Coding style

TypeScript is strict, with two-space indentation, extensionless imports, kebab-case filenames, and PascalCase components and types. Network access stays in `@lisca/client`. Framework-independent behavior belongs in `@lisca/utils` or `@lisca/ui-headless`. Shared primitives, patterns, and the shell belong in `@lisca/ui`. Rendered product workflows belong in `@lisca/instrument`. Rust uses `snake_case` modules and functions, `PascalCase` types, and `cargo fmt`. Python targets 3.11+, 88-character lines, and is checked by Ruff and `ty`.

## Testing

TypeScript tests use Vitest and are named `*.test.ts` or `*.test.tsx`, usually in a package `test/` directory. Bun fullstack tests use `bun test` under `apps/server/test-fullstack`. Rust integration tests belong in `crates/<crate>/tests/`. Python tests use `python/tests/test_*.py`. Add a focused regression test with a behavior change. Run the affected package first, for example `pnpm run --filter @lisca/client test`, then `pnpm run check` before review.

### Headless workflow QA

Read the [workflow contract](docs/agents/workflow.md) and [QA runbook](docs/agents/qa.md) before changing an operator journey. Run QA on demand in the checkout to test. Use `scripts/qa/run smoke` for the desktop, Docker and private fixture checks. Use `scripts/qa/run full` for the extended local suite. Run `scripts/qa/run nd2` for the mounted transfection acquisition and `scripts/qa/run czi` for the private static binding acquisition. Work from disposable fixture copies. Never commit private inputs, screenshots or logs.

Check `~/.local/state/lisca-qa/latest-{smoke,full,nd2,czi}/report.json` and the failed stage log. Compare two runs with `python3 scripts/qa/report.py compare PRIOR.json CURRENT.json`. Replay the failing stage on the recorded revision with the same fixture version before fixing it, then repeat the suite. Report the workflow ID, revision and any skipped checks.

## Commits and pull requests

Recent commits use short imperative summaries such as `Polish shell chrome and fix canvas theme live updates.` Keep each commit to one coherent change. Pull requests explain the user-visible outcome, name the affected apps and packages, link the GitHub issue, and report the validation you ran. Include screenshots for visual UI changes. Call out contract, schema, model, or migration impacts.

## Agent skills

### Issue tracker

Issues and specs are GitHub issues in `keejkrej/lisca`. See `docs/agents/issue-tracker.md`.

### Triage labels

`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

One root `CONTEXT.md` and `docs/adr/`. See `docs/agents/domain.md`.

### Effect UI

Shared controls and product frontends are pure TypeScript built with `@effect/ui`, `@effect/ui-kit`, and `@effect/ui-devtools` (no JSX, no SolidJS, no `@ui-sdk/core`). Before changing Effect UI components or controls, read the pinned package guide in `packages/ui/node_modules/@effect/ui/AGENTS.md`. Use `@lisca/ui/icons` (`@phosphor-icons/core` SVG paths) for icons. Use existing controls first, maintain their public interfaces, and validate behavior and appearance. See `docs/adr/0033-effect-ui-frontend.md`.

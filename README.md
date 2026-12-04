# LiSCA

Live-cell single-cell analysis for time-lapse microscopy of cells on micropattern arrays. LiSCA reads an acquisition — a Nikon ND2 file, a Zeiss CZI file, or a templated image folder — and keeps one workspace for alignment, ROI crops, annotations, and per-cell assay results.

LiSCA is one app. It runs the experiment end to end: assay setup, metadata, alignment, annotation, and assay analysis with summary tables and plots. Align and Annotate are stages in that app, not separate products.

GitHub Releases publish LiSCA from `lisca-v*` tags. Notebook zips use `notebooks-v*`.

Transfection can continue in the notebooks after LiSCA has saved the assay and the alignment. The notebooks read that `assay.json`. They do not ask for samples again. The handoff is [LiSCA, then the notebooks](docs/manual/paths.md).

The user-facing manual (workflow, assays, plots, how to cite) is a MkDocs site at [keejkrej.github.io/lisca](https://keejkrej.github.io/lisca/). Pages live in `docs/manual/`; the rest of `docs/` is developer notes and ADRs.

## Desktop app

LiSCA is the app to install. Linux is an AppImage in your home directory, so a later release can replace that file. macOS copies the app into `~/Applications`. Windows runs the installer for the current user.

macOS and Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/keejkrej/lisca/main/scripts/get-lisca.sh | bash
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/keejkrej/lisca/main/scripts/get-lisca.ps1 | iex
```

Existing Studio desktop installs discover the LiSCA release through a temporary mirrored `studio-update` manifest. On macOS and Linux, their normal updater path replaces the old app with LiSCA. On Windows the installer places LiSCA alongside Studio: launch LiSCA, then remove the old Studio app and shortcut by hand so the old client stops offering its own updates. New installs use `lisca-update`.

## Repository

pnpm, Vite+, and Cargo monorepo.

| Path                         | Contents                                                                                                                                  |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `apps/{web,server,desktop}/` | Effect UI `web/`, Rust `server/`, and Tauri `desktop/` for LiSCA                                                                          |
| `packages/`                  | TypeScript contracts, client, UI, and workspace fixtures                                                                                  |
| `crates/`                    | Rust libraries, including the `lisca` analysis crate with the `lisca-analyze` and `lisca-crop` binaries, and the `lisca-app` server crate |
| `python/`                    | ROI crop, dataset building, and training                                                                                                  |
| `notebooks/`                 | Jupyter export for Hub and local zip users (tags `notebooks-v*`)                                                                          |
| `models/`                    | Product models (Smart exclude, Smart segment)                                                                                             |
| `docs/`                      | Domain notes and ADRs; user manual in `docs/manual/`                                                                                      |

Assay weights (the transfection pattern U-Net, the killing ResNet) live with the assay repositories and on Hugging Face. See `models/README.md`.

## Related repositories

Assay science and the microscopy readers are public sibling repositories under [keejkrej](https://github.com/keejkrej). This repo pins the assay crates, and the transfection Python package, by git revision in `Cargo.toml` and `python/pyproject.toml`.

| Repository                                                                       | What it owns                                                                                                                                     |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| [lisca-transfection-assay](https://github.com/keejkrej/lisca-transfection-assay) | Transfection analysis: Python `transfection` and Rust `lisca-transfection` (segment, traces, AUC, fit, plots), plus the Python/Rust parity tests |
| [lisca-killing-assay](https://github.com/keejkrej/lisca-killing-assay)           | Death-reporter fluorescence, fluorescent engagement, and the killing classifier. Rust crate `lisca-killing`                                      |
| [mplot-rs](https://github.com/keejkrej/mplot-rs)                                 | Rust 2D plotting (`mplot`). Analysis figures are rendered with this crate                                                                        |
| [czi-rs](https://github.com/keejkrej/czi-rs)                                     | Zeiss CZI reader (`czi`)                                                                                                                         |
| [nd2-rs](https://github.com/keejkrej/nd2-rs)                                     | Nikon ND2 reader (`nd2`)                                                                                                                         |
| [marray-rs](https://github.com/keejkrej/marray-rs)                               | Pure-Rust scientific computing (`marray`): array, signal, image, and classical ML modules in the NumPy / SciPy style                             |
| [picasso-rs](https://github.com/keejkrej/picasso-rs)                             | Spot identify and Gaussian fit (`picasso`) for the LNP binding assay                                                                             |

## Install

Node.js 24, pnpm 12.5.1, and a stable Rust toolchain. `.mise.toml` pins Node and pnpm. The Python package needs [uv](https://docs.astral.sh/uv/) and Python 3.11 or newer.

```sh
git clone https://github.com/keejkrej/lisca.git
cd lisca
pnpm install
```

On Linux, the Tauri shells and plot fonts need `pkg-config`, OpenSSL, GTK 3, WebKitGTK 4.1, librsvg, and fontconfig. `.github/workflows/checks.yml` is the list the CI image installs.

Python crop and training tools:

```sh
cd python
uv sync --extra crop
```

`uv sync --extra analysis` also installs the transfection package. `uv sync --group train` adds the training stack. Details are in `python/README.md`.

## Use

Start LiSCA's web UI and Rust server:

```sh
pnpm dev
```

The UI listens on port 18767 and the Rust server on 19767.

Inspect LiSCA with a fixture workspace already open:

```sh
pnpm dev:mock
pnpm dev:mock -- --assay killing-death-reporter --stage cropped
```

That is the real LiSCA web UI on port 18777, with its server on 19777. It writes a fixture workspace under `.mock/` and opens that assay on Metadata once the server can read it. `pnpm dev` does not load this fixture. See `docs/adr/0010-studio-browser-mock.md`.

```sh
pnpm dev:desktop
pnpm serve
pnpm dist
```

`pnpm dev:desktop` starts the Tauri desktop shell. `pnpm serve` serves the built web app with its Rust server. `pnpm dist` packages the desktop installer.

### Native runtime slice

The Bun + Effect fullstack, napi-rs, and Rune migration is in progress; the existing web, Axum, and Tauri paths still ship. The slice is isolated: it does not hydrate, package, or change the updater.

```sh
pnpm native:build          # build the Node-API addon and binding.d.ts
pnpm native:smoke          # Node and Bun smoke against a real frame and grid
pnpm dev:fullstack         # Bun SSR host on /native-fullstack (port 18867)
pnpm test:fullstack        # Bun transport/SSR tests; real addon when built
pnpm typecheck:fullstack
```

Rune lives in `apps/desktop/rune`: `LISCA_WORKSPACE=<folder> cargo run -p lisca-rune`. Architecture is in `docs/design/native-runtime.md`; the decision is [ADR-0036](docs/adr/0036-bun-effect-native-fullstack.md).

Release tags publish LiSCA. See `docs/agents/releases.md`.

Materialize a sample workspace at a pipeline stage:

```sh
pnpm fixture:workspace -- --assay transfection --stage cropped --out ./tf-analyze
```

See `packages/fixtures/README.md`.

Run an assay on a workspace. Transfection stages call `lisca-transfection`. The killing commands call `lisca-killing` and require a matching `assay.json` type. `lnp-binding` calls Picasso and requires type `lnp-binding`. Classifier training stays in `lisca-killing-assay`.

```sh
cargo run -p lisca --bin lisca-analyze -- --help
cargo run -p lisca --bin lisca-analyze -- pipeline WORKSPACE
cargo run -p lisca --bin lisca-analyze -- killing-death-reporter WORKSPACE
cargo run -p lisca --bin lisca-analyze -- killing-engagement WORKSPACE
cargo run -p lisca --bin lisca-analyze -- lnp-binding WORKSPACE
```

Crop an ND2 or CZI source into `roi/`:

```sh
cd python
uv run lisca crop --workspace WORKSPACE --source SOURCE.nd2 --positions 0,1,2
```

The Rust crop binary follows the same server path:

```sh
cargo run -p lisca --bin lisca-crop --no-default-features -- --workspace WORKSPACE --source SOURCE.nd2
```

Notebooks for JupyterHub or a laptop zip come from the `notebooks` branch:

```sh
curl -fsSL https://raw.githubusercontent.com/keejkrej/lisca/main/scripts/get-notebooks.sh | bash
```

See `notebooks/README.md`.

## Check

```sh
pnpm check
cd python && uv run pytest
```

`pnpm check` runs lint, TypeScript, contract generation, Rust check and Clippy, and the workspace tests. `pnpm fmt` formats the JavaScript and TypeScript tree.

Domain language is in `CONTEXT.md`. Decisions are in `docs/adr/`. Analysis layout is in `docs/analysis/analysis.md`. LiSCA troubleshooting is in `docs/ui/troubleshooting.md`.

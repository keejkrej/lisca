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

pnpm, Bun, and Cargo monorepo.

| Path                        | Contents                                                                                                               |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `apps/server/src/fullstack` | Bun + Effect product host and browser transport                                                                        |
| `apps/desktop`              | Rune desktop identity, packaging, and updater                                                                          |
| `packages/`                 | TypeScript UI, contracts, client, fixtures, and the `@lisca/native` addon loader                                       |
| `crates/`                   | Native core and adapter, updater/signer, and the `lisca` analysis crate with the `lisca-analyze`/`lisca-crop` binaries |
| `python/`                   | ROI crop, dataset building, and training                                                                               |
| `notebooks/`                | Jupyter export for Hub and local zip users (tags `notebooks-v*`)                                                       |
| `models/`                   | Product models (Smart exclude, Smart segment)                                                                          |
| `docs/`                     | Domain notes and ADRs; user manual in `docs/manual/`                                                                   |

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

Node.js 24, Bun 1.3.14, pnpm 12.5.1, and a stable Rust toolchain. `.mise.toml` pins Node and pnpm. The Python package needs [uv](https://docs.astral.sh/uv/) and Python 3.11 or newer.

```sh
git clone https://github.com/keejkrej/lisca.git
cd lisca
pnpm install
```

On Linux, the Rune shell and plot fonts need `pkg-config`, OpenSSL, fontconfig, X11, Wayland, and xkbcommon development packages. `.github/workflows/checks.yml` is the list the CI image installs. There are no GTK or WebKit dependencies.

Python crop and training tools:

```sh
cd python
uv sync --extra crop
```

`uv sync --extra analysis` also installs the transfection package. `uv sync --group train` adds the training stack. Details are in `python/README.md`.

## Use

From the repository root, start the LiSCA Bun + Effect host:

```sh
pnpm dev
```

Open the printed URL (by default `http://127.0.0.1:18767/assay`) or run
`pnpm dev -- --open` to launch a browser automatically. On first visit, choose
**Skip** to go straight to the assay chooser. To open an existing run, use
`pnpm dev -- --open --workspace /path/to/workspace`. The host builds the
`@lisca/native` addon first if it is missing.

Inspect LiSCA with a fixture workspace already open:

```sh
pnpm dev:mock
pnpm dev:mock -- --assay killing-death-reporter --stage cropped
```

The same host opens the fixture on port 18777. Each default `pnpm dev:mock`
launch replaces `.mock/`. Keep experiments outside that folder. See
[ADR-0010](docs/adr/0010-studio-browser-mock.md).

```sh
pnpm dev:desktop
pnpm serve
pnpm build
pnpm dist
```

`pnpm dev:desktop` runs the pure-Rust Rune shell. `pnpm serve` starts the Bun
host on the loopback dev port; Docker publishes nginx on loopback too. Remote
access needs an SSH tunnel or an authenticated reverse proxy. `pnpm build` writes
the client bundle with `Bun.build`. `pnpm dist` builds the Rune desktop app and
packages the host OS installer (macOS `.app`/DMG, NSIS, or AppImage).

### Recover a workspace

- **A crop replacement is blocked.** A changed grid can assign the same ROI
  number to different pixels. If LiSCA finds saved masks, annotations, exclusions
  or extra files at that position, keep the workspace intact. Open the same
  acquisition in a new workspace and crop there.
- **Analysis is incomplete.** Keep the hidden workspace files intact. If another
  window is analyzing the workspace, wait for it to finish, then refresh the
  browser or choose **Reload results** on desktop. If the run was interrupted or
  a step cannot be retried, resolve any reported input error and press
  **Analyze** in **Annotate** to run the full analysis again.

### Native runtime

```sh
pnpm native:build          # build the Node-API addon and binding.d.ts
pnpm native:smoke          # Node and Bun smoke against a real frame and grid
pnpm dev:fullstack         # Bun host on /assay (port 18867)
pnpm test:fullstack        # Bun transport/SSR tests; real addon when built
pnpm typecheck:fullstack
```

The architecture is in `docs/design/native-runtime.md`; the decision is
[ADR-0037](docs/adr/0037-native-delivery-cutover.md). Rune lives in
`apps/desktop/rune`: `LISCA_WORKSPACE=<folder> pnpm dev:desktop`.

### Docker

```sh
sudo ./scripts/setup-lisca-host.sh
docker compose up --build
```

The container runs Bun on loopback and publishes nginx on
`127.0.0.1:${PUBLIC_PORT:-18767}`. It is loopback-only because the host has no
authentication: use an SSH tunnel or an authenticated reverse proxy for remote
access. The file, source, and workspace routes only accept paths under
`LISCA_FS_ROOTS` (`/root/workspace:/root/source` in the image), so a request
cannot select `/etc` or another host directory. Mounts are
`${LISCA_ROOT:-/var/lisca}/{workspace,source,config,cache}`. See
`docs/analysis/analysis.md` and `scripts/setup-lisca-host.sh` for the host
layout.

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

`pnpm check` runs lint, TypeScript, the native-interface invariant, Rust check and Clippy, and the workspace tests. `pnpm fmt` formats the JavaScript and TypeScript tree.

`pnpm test:ui-parity` measures the Assay shell and Open/New buttons in the current web build and Rune executable at 1440 × 900, 1× scale, in both themes. It checks the real accessibility trees and allows at most 1 CSS pixel of box drift. Build the desktop with `cargo build --release -p lisca-rune --locked` or set `LISCA_UI_RUNE` to an executable from the same checkout. If Chromium or Chrome is outside PATH, set `LISCA_UI_BROWSER` to its executable or to Microsoft Edge. The check starts a temporary browser profile and a loopback fixture host.

Domain language is in `CONTEXT.md`. Decisions are in `docs/adr/`. Analysis layout is in `docs/analysis/analysis.md`. LiSCA troubleshooting is in `docs/ui/troubleshooting.md`.

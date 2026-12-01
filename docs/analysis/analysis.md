# Studio analysis

## TypeScript (`@lisca/analysis`)

Pure **results model** for the Studio web app. Layout mirrors Rust `analysis/assays/<name>/`:

- `shared/plots.ts` — catalog of Rust PNG artifacts, sectioning, assay inference
- `assays/transfection/catalog.ts` — transfection plot filenames, labels, and workspace vs sample scope
- `assays/killing/catalog.ts` — killing plot filenames and labels
- `assays/binding/catalog.ts` — LNP-binding plot filenames and labels

The package is pure model logic. Studio-coupled atoms live in
`apps/studio/web/src/atoms/studio-analysis-atoms.ts`, where the model is wired to the
`StudioPortService` runtime.

## Analysis gallery

`apps/studio/web/src/analysis/analysis-plot-gallery.tsx` shows the PNG files the Rust
pipeline already wrote via mplot-rs (`AnalysisPlotGallery`). There is no in-app chart
renderer. Studio lists PNGs from the analysis manifest (`results/*.png` workspace
boxplots and `results/<sample>/*.png` packs) and serves them at `GET /fs/file?path=`.
Per-sample titles include the sample folder (for example
`Intensity traces (A431_aiLNP)`).

Views follow the assay. Every assay has Traces (each cell, plus a shared-y
companion) and Traces summary (mean, median, and interquartile range, plus
shared y). The light band on a summary plot is the interquartile range (25th to
75th percentile) at each time. Killing and LNP binding stop there. Transfection
also has Mask area (foreground pixel count of the segmentation mask vs time),
Traces fit, AUC, Parameters, and Parameters comparison. Per-sample plots use two
columns. Plots that already contain every sample use one column. Studio plot
y-limits include every finite value with headroom so traces and engager counts
are not clipped. Contrast sliders on Align and Annotate are display-only; they
do not change analysis numbers.

## Workspace fixtures (e2e / agents)

`@lisca/fixtures` writes a real on-disk source folder or workspace so tests and
agents can skip earlier pipeline steps.

```sh
# Only test analysis
pnpm run fixture:workspace -- --assay transfection --stage cropped --out /tmp/tf-analyze

# Only test align
pnpm run fixture:workspace -- --assay killing-death-reporter --stage assay --out /tmp/kill-align
```

Stages: `source`, `assay`, `aligned`, `cropped`, `annotated`, `analyzed`.
See `packages/fixtures/README.md`.

## Rust pipeline

Native analysis pipeline in `crates/lisca/src/analysis/` plus git crates for
mature assays. ROI stacks under `roi/` come from **Studio crop**, CLI (`lisca-crop`),
or the notebooks zip (`lisca.services.crop` in `python/`) — not from the light Aligner shell. The running workflow
depends on `assay.json` → root `type`:

| Assay                    | Goal source (not implementation reference)                                                                                    | Pipeline                                                                                 |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| `transfection`           | [`lisca-transfection-assay`](https://github.com/keejkrej/lisca-transfection-assay) — Python + Rust crate imported via git URL | segment → traces → AUC → fit (+ plots) in `lisca-transfection`                           |
| `killing-death-reporter` | [`lisca-killing-assay`](https://github.com/keejkrej/lisca-killing-assay) — Rust crate imported via git URL                    | traces → plot-traces → viability (+ survival/kill/death-time figures) in `lisca-killing` |
| `killing-engagement`     | [`lisca-killing-assay`](https://github.com/keejkrej/lisca-killing-assay) — Rust crate imported via git URL                    | count → plot-traces → summary workbooks in `lisca-killing`                               |
| `lnp-binding`            | [`lisca-binding-assay`](https://github.com/keejkrej/lisca-binding-assay) — Rust crate imported via git URL                    | detect → plot-traces → summary workbooks in `lisca-binding`                              |

Numeric stages, XLSX workbooks, and PNG plots run in the imported sidecar crates
([`lisca-transfection`](https://github.com/keejkrej/lisca-transfection-assay),
[`lisca-killing`](https://github.com/keejkrej/lisca-killing-assay), and
[`lisca-binding`](https://github.com/keejkrej/lisca-binding-assay)) via
[**mplot-rs**](https://github.com/keejkrej/mplot-rs). Death-reporter killing and fluorescent engagement do not load a model. Desktop packaging does not download or bundle ONNX weights.

**Python-first → imported crate process, tolerances, and assay map:** [`parity.md`](./parity.md). Transfection Python+Rust parity lives in the sidecar (`docs/parity.md` there). Agent workflow: `/lisca-parity`.

## Design stance

Sibling **goal sources** (`lisca-*-assay` packages) own **what** to compute, **which files** to read/write, and their `mplot-rs` figures. Transfection analysis is imported from `lisca-transfection-assay` (git crate + Python package), killing analysis from [`lisca-killing-assay`](https://github.com/keejkrej/lisca-killing-assay), and LNP binding from [`lisca-binding-assay`](https://github.com/keejkrej/lisca-binding-assay). Studio keeps scheduling, progress, and manifest discovery ([ADR-0027](../adr/0027-thin-sidecar-assay-callers.md)).

Rust in this crate stays a thin caller:

- Crop in `lisca-crop`; sample-position mapping in `sample.rs`; manifest listing in `output.rs`.
- Transfection stages: call `lisca-transfection` (Otsu, traces, AUC, fit, workbooks, plots) from `assays/transfection/mod.rs`.
- Product Smart segment (`Xenova/slimsam-77-uniform`) stays in `models/` (downloaded on demand into `<config_dir>/models/`, [ADR-0026](../adr/0026-on-demand-smart-model-cache.md)).
- Killing stages: call `lisca-killing` (death-reporter fluorescence, PI-step viability, survival/kill/death-time figures, engagement counts, and the classifier) from `assays/killing/{death_reporter.rs,engagement.rs}`.
- Binding stages: call `lisca-binding` (`lnp_binding` Picasso spot detection, tables, workbooks, and trace plots) from `assays/binding/mod.rs`.
- Parity for each assay is judged in its sidecar; this repo’s wrapper tests check that dispatch still writes the workspace contract.

## Transfection pipeline

Order matches `transfection pipeline` / `lisca-analyze pipeline`:

```
assay.json → segment → traces → plot-traces → auc → plot-auc → fit → plot-fit → CSV/XLSX outputs
```

Progress stages (HTTP/WS contract): `preparing → segment → traces → auc → fit → completed`.

Plot steps run between their corresponding table stages but do not emit separate progress events.

Studio schedules the Analysis run as Steps: `analysis/transfection/segment/Pos{n}`
and `analysis/transfection/traces/Pos{n}` (one Step per Position; Rust entry point
`lisca_transfection::run_position_traces`), then `analysis/transfection/plot-traces`,
`auc`, `plot-auc`, `fit`, and `plot-fit`. The `traces` stage writes the per-Position
`analysis/Pos{n}/ch{m}.csv` files (`AnalysisCsvFile.kind` `"traces"`).

### Compare matched transfection samples

Run the offline plotting script from `python/` after analysis. Each invocation reads one workspace and writes PNGs to a separate directory. It does not rerun trace extraction or fitting.

```sh
uv run --python 3.12 --extra analysis --extra crop python scripts/plot_paired_transfection.py \
  /path/to/workspace pairs.csv --out ./comparison --hours 5
```

In `pairs.csv`, use the exact sample names from `assay.json`. Give each panel (`pair`) in a figure (`group`) the same two series. Row order determines the display order. The optional `note` appears with the trace or fit count. Each sample must have one signal channel.

```csv
sample,group,pair,series,note
CellsControlLow,Cells,Low,Control,
CellsVariantLow,Cells,Low,Variant,
CellsControlHigh,Cells,High,Control,
CellsVariantHigh,Cells,High,Variant,
```

The script writes a paired trace figure (median and IQR across individual traces), an onset-versus-expression-rate scatter, and separate onset and expression-rate boxplots for each group. `--hours` zooms the trace plots and scales each group's shared y-axis to the displayed interval. Omit it for the full acquisition, or use `--plots traces` or `--plots kinetics` to render only those figures. Onset plots keep zero-minute fits. The expression-rate boxplots use a log axis zoomed around the IQRs; whiskers may be clipped and outlier dots are hidden.

## Killing pipeline

Death reporter (`assayId` `killing-death-reporter`) measures fluorescence in each existing ROI crop. It does not segment, detect cells, fit a curve, or run a classifier. The signal channel comes from `analysis.channels.signal`. Each crop plane at z=0 uses the same full-frame reduction as transfection `analysis.skipSegment`: area is the pixel count, background is the 10th percentile, and corrected fluorescence is the sum minus area times background.

```
assay.json → analysis/Pos{n}/ch{m}.csv → results/<sample>/traces.xlsx + one PNG per sample
```

Studio steps: `analysis/killing/traces/Pos{n}` (one per Position), then
`analysis/killing/plot-traces`, then finalize. Each PNG is one sample.
`traces.png` is every cell. `traces_summary.png` is the mean, median, and
interquartile range. `_shared_y` uses one scale across samples. Studio shows
the trace pair on Traces and the summary pair on Traces summary, two samples
per row. The Excel file is the table to replot.

### Killing outputs

| Path                                                                 | Role                                                                         |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `analysis/Pos{n}/ch{m}.csv`                                          | Per-cell fluorescence (`roi`, `t`, `area`, `background`, `sum`, `corrected`) |
| `results/<sample>/traces.xlsx`                                       | Those rows for the sample, with a `pos` column                               |
| `results/<sample>/traces.png`, `traces_shared_y.png`                 | Per-cell fluorescence for that sample                                        |
| `results/<sample>/traces_summary.png`, `traces_summary_shared_y.png` | Mean, median, and interquartile range of that fluorescence                   |

`ch{m}` is a signal channel, not the segmentation channel. There is no CSV under
`results/` and no subplot grid. Older killing Workspaces wrote
`timeseries/Pos{n}/`; the `killing_traces_dir` migration renames it to `traces/`
on open (see [Workspace migrations](#workspace-migrations)). The live writer does
not use `traces/`.

### Engagement

`killing-engagement` counts round spots on the first signal channel inside each
ROI. The spot diameter is about 10 pixels (kept when the equivalent diameter is
7 to 13 pixels). Every ROI in a position shares one scale: the median
background, plus 8 robust noise widths. A crop is not stretched to its own
brightest pixel. Two touching spots are split by a distance-transform
watershed. `t_cells` is that integer spot count. `engagements` still records whether a
spot touches the brightfield tumor mask. The gallery plots `t_cells`. Summary
plots and `t_cells_mean` are fractional because they average those integer counts
across ROIs or frames; the shaded band is the interquartile range of the same
values.

Studio offers the card in the picker. See
[ADR-0009](../adr/0009-shared-killing-workspace.md).

| Path                                             | Role                                              |
| ------------------------------------------------ | ------------------------------------------------- |
| `analysis/Pos{n}/engagement.csv`                 | Per-frame `tumor_cells`, `t_cells`, `engagements` |
| `analysis/Pos{n}/engagement_summary.csv`         | Mean counts per ROI                               |
| `results/<sample>/engagement.xlsx`               | Those rows for the sample, with a `pos` column    |
| `results/<sample>/engagement_summary.xlsx`       | Mean counts per ROI, with a `pos` column          |
| `results/<sample>/engagement_traces.png`         | Per-cell engager counts for that sample           |
| `results/<sample>/engagement_traces_summary.png` | Mean, median, and interquartile range             |

Shared-y companions use the same names with `_shared_y`. Filenames stay off
`traces.png` and `traces.xlsx`, so a death-reporter run on the same workspace
keeps `analysis/Pos{n}/ch{m}.csv` and `results/<sample>/traces.*`. There is no
CSV under `results/`.

## Binding pipeline

LNP binding (`assayId` `lnp-binding`) localizes fluorescent particles in each
ROI crop with [lisca-binding-assay](https://github.com/keejkrej/lisca-binding-assay)
(crate `lisca-binding`, backed by [picasso-rs](https://github.com/keejkrej/picasso-rs)
`detect_spots_u16_slice`, net-gradient identify + 2D Gaussian fit). Spots are
assigned to the Pattern ROI they were measured in. The Signal channel is the
first `analysis.channels.signal` index. Detection knobs are `analysis.minGradient`
(default **50**) and `analysis.boxSize` (odd, default **7**). `analysis/assays/binding/mod.rs`
is a thin caller into `lisca-binding`. See [ADR-0027](../adr/0027-thin-sidecar-assay-callers.md)
(superseding [ADR-0015](../adr/0015-in-tree-lnp-binding.md)).

```
assay.json → analysis/Pos{n}/spots.csv + binding.csv → results/<sample>/binding.xlsx + binding_traces*.png
```

Studio steps: `analysis/lnp-binding/detect/Pos{n}` (one per Position), then
`analysis/lnp-binding/plot-traces`, then finalize. The gallery plots `spot_count`.
Filenames stay off `traces.png` and `engagement_traces.png`.

| Path                                                                                 | Role                                                                                       |
| ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ |
| `analysis/Pos{n}/spots.csv`                                                          | Per-spot Picasso fit (`roi`, `t`, `x`, `y`, `intensity`, `photons`, `fwhm`, `sx`, `sy`, …) |
| `analysis/Pos{n}/binding.csv`                                                        | Per-frame `spot_count`, `intensity_sum`, `cumulative_count`                                |
| `analysis/Pos{n}/binding_summary.csv`                                                | Mean counts per ROI                                                                        |
| `results/<sample>/spots.xlsx`                                                        | Localizations for the sample, with a `pos` column                                          |
| `results/<sample>/binding.xlsx`                                                      | Count rows for the sample, with a `pos` column                                             |
| `results/<sample>/binding_summary.xlsx`                                              | Mean counts per ROI, with a `pos` column                                                   |
| `results/<sample>/binding_traces.png`, `binding_traces_shared_y.png`                 | Per-cell spot counts for that sample                                                       |
| `results/<sample>/binding_traces_summary.png`, `binding_traces_summary_shared_y.png` | Mean, median, and interquartile range                                                      |

`cumulative_count` is Picasso's new-event count: a later-frame spot increments it
when it is at least 5 px from every earlier spot in that ROI.

## Workspace I/O

Folder names, bbox CSV (`roi, x, y, w, h`), `roi/Pos{n}/index.json`, and locked
analysis/results column names live in [`schema.md`](./schema.md). Import folder
names from `lisca.core.paths` / crate `lisca-workspace`. Grid `i,j` lives in
`align/Pos{n}.json`; bbox CSV is an export artifact. `crop` is not a live header
alias — `migrate_workspace` rewrites it on open (see [Workspace migrations](#workspace-migrations)).

| Path                     | Role                                                                                                                                |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| `assay.json`             | Nested domain contract (`type`, `data`, `workspace`, `interval`, `samples`, optional `analysis` with `channels` / `sampleChannels`) |
| `bbox/PosN.csv`          | ROI boxes (`roi,x,y,w,h`). See [`schema.md`](./schema.md).                                                                          |
| `roi/PosN/`              | Cropped ROI stacks + slim `index.json` — see [`schema.md`](./schema.md)                                                             |
| `mask/PosN/`             | Per-frame segmentation masks (`uint8` TIFF stacks)                                                                                  |
| `analysis/` / `results/` | Shared folder names. Table columns: [`schema.md`](./schema.md). CSV only under `analysis/`; XLSX and PNG under `results/<sample>/`. |

There is no `traces/` folder for transfection (its Traces are `analysis/Pos{n}/ch{m}.csv`), no combined results tables, and no CSV under `results/` for transfection. Studio results UI displays PNG files; it does not re-render plots from CSVs.

### Workspace migrations

Tools call `migrate_workspace` (Rust `crates/lisca/src/migrations`, Python
`lisca.migrations`) once when they open a Workspace, so live parsers stay strict
and never read old names. Migrations run in order, are idempotent, and report the
paths they rewrote:

| Migration               | Rewrites                                                                                                                                                                                                                                                                                                                         |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bbox_crop_to_roi`      | `bbox/Pos{n}.csv` header `crop` → `roi`                                                                                                                                                                                                                                                                                          |
| `assay_samples_by_name` | `assay.json`: drops `samples[].slideChannel` (blank names become `Sample {slideChannel}`); `analysis.sampleChannels[].slideChannel` → `sample` (that Sample's name); `mask` → `segmentation` in `analysis.channels` and each `sampleChannels` row. Errors on duplicate names, an unknown `slideChannel`, or a key in both forms. |
| `killing_traces_dir`    | Killing `timeseries/` → `traces/`. If both exist, an empty or byte-identical `timeseries/` is removed; differing trees are an error.                                                                                                                                                                                             |

Details: [`schema.md`](./schema.md).

## Module map

```
analysis.rs            # crate module root (no mod.rs)
analysis/
  array.rs             # Frame2D, masked ROI stats, trapz AUC, kinetic basis, ndarray-stats quantiles
  sample.rs            # SampleAnalysis / SampleMapping, build_sample_mapping (shared)
  position_index.rs    # Position index resolution and pre-0.5.1 encoding checks
  output.rs            # Studio results gallery discovery and output inspection
  assays/
    mod.rs             # match assay type → symmetric sidecar caller
    binding/
      mod.rs           # thin caller into `lisca-binding`
    killing/
      mod.rs           # shared mapping helpers for `lisca-killing`
      death_reporter.rs # thin caller into `lisca-killing` death-reporter pipeline + plots
      engagement.rs    # thin caller into `lisca-killing` engagement pipeline + plots
    transfection/
      mod.rs           # thin caller into `lisca-transfection`
```

| Module                       | Goal                                                                       |
| ---------------------------- | -------------------------------------------------------------------------- |
| `assays/transfection/mod.rs` | Thin caller into `lisca-transfection`                                      |
| `lisca-transfection` (git)   | Otsu, traces, AUC, kinetic fit, PNG plots, sample XLSX publishers          |
| `assays/killing/`            | Thin callers into `lisca-killing` (`death_reporter.rs`, `engagement.rs`)   |
| `lisca-killing` (git)        | Death-reporter fluorescence, engagement, PNG plots, sample XLSX publishers |
| `assays/binding/mod.rs`      | Thin caller into `lisca-binding`                                           |
| `lisca-binding` (git)        | Picasso spot detect, binding CSVs, PNG plots, sample XLSX publishers       |

Adding a new assay type: implement kernels, workbooks, and `mplot-rs` figures in its sibling `lisca-*-assay` repository, create `assays/<name>/mod.rs` as a thin caller, and register it in `assays/mod.rs` ([ADR-0027](../adr/0027-thin-sidecar-assay-callers.md)).

## Plot runtime

Plots render natively in Rust inside each sibling assay crate (`mplot-rs`, no Python sidecar). Figure layout constants match transfection (`12×8` in, log-scale AUC boxplot, fluor trace colors, etc.). Transfection `run_plot_*` writes PNG only; `publish_sample_*_xlsx` (Studio/`lisca-analyze` plot commands and pipeline) writes `results/<sample>/{traces,auc,fit}.xlsx`. Per-sample kinetic scatters are log-log joint plots (`expression_rate_vs_onset_time.png`, `expression_rate_vs_mrna_lifetime.png`).

## Parity expectations (outputs, not code)

Summary — full process, tolerances table, and lifecycle in [`parity.md`](./parity.md):

- **Contract parity**: `assay.json` semantics, output paths, CSV column names, PNG filenames Studio expects.
- **Scientific parity**: same definitions (e.g. corrected = intensity − area × background; trapezoidal AUC; kill monotonicity clean).
- **Not required**: matching Python module names, NumPy vs loop structure, or bitwise float identity.
- Position ranges in `assay.json` use **inclusive** Studio semantics (`1:12` → positions 1…12).
- Segmentation defaults: Otsu backend in `lisca-transfection` with `variation_radius=2`, `gaussian_sigma=1.0`.

- Transfection fit uses the **basic translation–degradation model** (no maturation). The sidecar fits each trace independently, using its first sustained rise and any plateau before sustained decline. It estimates onset continuously within a local window and ignores `analysis.maxOnsetMinutes` in older workspaces. If there is no usable rise, the fit reports `success=false` with blank parameters. A successful fit assumes no protein degradation in the selected region: `protein_lifetime = 0` means unmeasured, not a zero half-life. Existing positive lifetimes still represent half-lives. CSV columns are unchanged; stored times are minutes, and plots may show hours. See [ADR-0034](../adr/0034-transfection-fit-without-measured-protein-lifetime.md) and the [sidecar fitting guide](https://github.com/keejkrej/lisca-transfection-assay/blob/main/docs/fitting.md).
- Comparing two finished Workspaces is not an analysis stage. The offline script is [`batch-harmonization.md`](./batch-harmonization.md).
- Frame interval (`interval.value` / `interval.unit`) is **general**. Transfection defaults to **10 minutes** when omitted. Studio prefills death-reporter killing at **5 minutes**; analysis still requires an explicit positive interval for killing when `interval.value` is missing. Optional `analysis.skipSegment` skips Otsu and uses full-ROI p10 background.
- Samples are `samples[]: {name, positions}`. With `positionIndexVersion: 1`, `positions` is 0-based indices into the source position list (never shown): one index (`3`), an inclusive range (`0:4`), or several of those separated by commas (`0:4,20:24`). A gap stays a gap. A missing version is the pre-0.5.1 encoding (folder name lookup, then index; ND2/CZI already indices) and must be migrated or refused so an old range cannot silently select a neighbour. A Sample is identified by its name: non-empty after trim and unique within the assay (compared trimmed). The sample mapping (`build_sample_mapping` → `SampleMapping` of `SampleAnalysis`) keeps assay order. `results/<sample>/` uses the filesystem-safe name, prefixed with the 0-based assay index (`{index}_{safe}`) only when two names sanitize to the same folder.
- Channel indices live under `analysis`, not on sample rows: `analysis.channels.{segmentation,signal}` (default Segmentation channel and Signal channels) and optional `analysis.sampleChannels[]` overrides `{sample, segmentation, signal}`, where `sample` is a `samples[].name`. `signal` is a non-empty int list (one Trace CSV per Signal channel).

  ```json
  {
    "samples": [
      { "name": "A431_aiLNP", "positions": "0:39" },
      { "name": "A549_aiLNP", "positions": "40:79" }
    ],
    "analysis": {
      "channels": { "segmentation": 0, "signal": [1] },
      "sampleChannels": [{ "sample": "A549_aiLNP", "segmentation": 0, "signal": [2] }]
    }
  }
  ```

## Parity CLI (`lisca-analyze`)

Transfection stages are shaped like sibling [`lisca-transfection-assay`](https://github.com/keejkrej/lisca-transfection-assay) so the same workspace can be driven from either side. Those stages call `lisca-transfection`. `killing-death-reporter`, `killing-engagement`, and `lnp-binding` take a workspace path only and dispatch to `lisca-killing` and `lisca-binding`. `killing-death-reporter` requires `assay.json` type `killing-death-reporter`. Process and side-by-side recipe: [`parity.md`](./parity.md).

```sh
cargo build -p lisca --release --bin lisca-analyze

# Transfection stage commands (mapping from assay.json)
./target/release/lisca-analyze segment ~/data/TF84
./target/release/lisca-analyze traces ~/data/TF84
./target/release/lisca-analyze auc ~/data/TF84
./target/release/lisca-analyze fit ~/data/TF84
./target/release/lisca-analyze plot-traces ~/data/TF84
./target/release/lisca-analyze plot-auc ~/data/TF84
./target/release/lisca-analyze plot-fit ~/data/TF84

# Full transfection pipeline from assay.json
./target/release/lisca-analyze pipeline ~/data/TF84

# Killing assays (workspace path only; no --interval, no --assay)
./target/release/lisca-analyze killing-death-reporter ~/data/killing_pi
./target/release/lisca-analyze killing-engagement ~/data/killing_tcell

# LNP binding (workspace path only; knobs on assay.json)
./target/release/lisca-analyze lnp-binding ~/data/lnp_binding
```

`killing-death-reporter` writes fluorescence CSVs, `results/<sample>/traces.xlsx`, and `traces.png`, `traces_shared_y.png`, `traces_summary.png`, `traces_summary_shared_y.png`. `killing-engagement` writes `engagement.csv`, `engagement_summary.csv`, the engagement workbooks, and `engagement_traces.png`, `engagement_traces_shared_y.png`, `engagement_traces_summary.png`, `engagement_traces_summary_shared_y.png`. `lnp-binding` writes `spots.csv`, `binding.csv`, `binding_summary.csv`, the binding workbooks, and `binding_traces.png`, `binding_traces_shared_y.png`, `binding_traces_summary.png`, `binding_traces_summary_shared_y.png`.

Transfection `--interval` may be omitted when `assay.json` has `interval`. `--assay` defaults to `<workspace>/assay.json`. Plot commands also accept transfection-style paths (`…/analysis`, `…/analysis/PosN/auc.csv`, `…/analysis/PosN/fit.csv`). Those flags are transfection stage options.

## Tests

```sh
cargo test -p lisca
cargo test -p lisca --test transfection_parity -- --ignored   # needs sibling assay + uv
```

Unit tests live under each `analysis/` submodule. Integration tests in `crates/lisca/tests/transfection_parity.rs` build a minimal synthetic workspace and compare stages to transfection reference formulas. Tolerances and ignored Python e2e: [`parity.md`](./parity.md).

## Troubleshooting

Studio UI errors (crop access denied, stuck tasks, position encoding) are in
[`docs/ui/troubleshooting.md`](../ui/troubleshooting.md).

- **`positionIndexVersion` missing.** Pre-0.5.1 `assay.json` files use folder-name
  lookup (then index) for folder sources and 0-based indices for ND2/CZI. Studio
  and `lisca-analyze` migrate that encoding to the same physical positions or
  refuse. They do not guess a neighbour. Re-select positions on Metadata if load
  refuses.
- **Version 1 without the image source.** Analysis will not treat those indices
  as `Pos{n}` names. Open the original ND2, CZI, or folder.
- **Plots clip traces or engager counts.** Y-limits now include min and max with
  headroom. Re-run plot stages after upgrading to Studio 0.5.1.
- **Brightness looks wrong.** Align/Annotate contrast does not change CSV values.
  Unlock for raw domain, or press Auto and Lock to keep one window on every frame.

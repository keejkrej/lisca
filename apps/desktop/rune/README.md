# `lisca-rune`

LiSCA's pure-Rust desktop shell on [Rune](https://github.com/anomalyco/rune). One native
window, titled **LiSCA**, owns one `lisca_native::NativeRuntime` in process: the workspace
reader, the shared task scheduler, and its long-lived Tokio executor. No FFI, HTTP server,
Tauri IPC, or runtime-per-pane sits between the view and the core.

This is the packaged desktop shell. `scripts/package-lisca.ts` builds it into the
macOS `.app`/DMG, NSIS installer, or AppImage and wires signing and the update
feed. The control/MCP and inference capabilities here are native and real.

## Workflows

- **Assay** — choose an assay and open or create a workspace with the native folder
  picker. `LISCA_WORKSPACE` opens a specific workspace for scripted runs. Dialog answers
  are fenced by a request token.
- **Metadata** — edit the acquisition, sample groups, interval, and channels through the
  structured form or advanced JSON editor. Both save the complete canonical `assay.json`
  through `NativeInterface::save_assay` and preserve assay fields outside the form.
- **Align** — scan the source, step positions/time/channels, map frame samples through an
  adjustable display contrast window, detect the lattice, choose Rect/Square/Hex, click a
  detected pattern to include or exclude it from the saved state, and publish bbox + align
  state through `save_bbox`. The workspace's assay groups scope navigation to their
  source positions. Choose whether to skip or replace existing crops before starting a
  crop on the shared runtime host.
- **Annotate** — scan `roi/Pos{n}/index.json`, load ROI frames and annotations, edit
  workspace labels, paint or erase mask pixels with a tested brush, add Smart-segment
  foreground points, run the real SlimSAM path, and save mask PNG + JSON atomically. The
  Save control is attached only while the frame is dirty.
- **Analysis** — start the assay DAG, track and retry the live task's steps, and inspect
  the result plots in the analysis gallery. Label-free inference reports
  the host's actual configuration; no labels are invented when no provider is configured.
- **Tasks** — Annotate shows crop tasks and Analysis shows analysis tasks from the
  shared scheduler. Select a task to inspect its details, cancel work, dismiss a
  completed task, or retry a failed step.
- **Settings / workspace control** — shows the shared `WorkspaceControl` mode, agent name,
  active operation, revision, elapsed time, and the last transition's measured duration.
  Pause, Take over, Hand back, and Stop cancel a running crop/analysis when the control
  transition says so. Rune writes use
  `Actor::Human`; an agent-owned workspace rejects them with the native typed conflict.
- **Settings / MCP** — copies a client configuration that launches LiSCA with
  `--mcp --window`. Newline-delimited JSON-RPC on standard input and output
  dispatches to `lisca_control::ControlHost` in process. The optional window
  shares the session's workspace control and task runtime.
- **Settings / label-free inference** — provider/key configuration goes through the host's
  scoped `InferenceService` via `configure_inference`; health and reference-set operations use
  the same host. The API key is a secure write-only field, cleared after saving and absent
  from health, logs, and hydrated UI. Native `InferenceConfigV1` has no custom Ollama endpoint
  field, so the UI states that instead of pretending to set one.
- **Settings / updates** — reads `apps/desktop/product.json` for identity, version, feed,
  and public key and calls `lisca-updater` through one worker. One automatic check runs at
  launch; manual checks share that worker. An available update shows notes and an explicit
  Download and install action, which verifies the Minisign signature and complete platform
  identity before applying the native `InstallPlan` and requesting relaunch. A cargo run has
  no packaged bundle, so it is labelled development-only and never attempts self-replacement.
  The native updater has no mid-flight cancellation hook; the UI says so rather than showing
  a fake Cancel button.

## Keyboard shortcuts

Use Ctrl on Windows and Linux or Command on macOS. Hold the modifier to see
the stage numbers in the workflow rail. The Quick guide lists the shortcuts
for the current stage.

| Stage               | Shortcuts                                                                                                                                                                                                                              |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| All workflow stages | Modifier+1–5 switches stages, Modifier+↑/↓ moves to the previous or next stage, and Modifier+E toggles Expert.                                                                                                                         |
| Assay               | Modifier+O opens a workspace and Modifier+N creates one.                                                                                                                                                                               |
| Metadata            | Modifier+S saves the assay.                                                                                                                                                                                                            |
| Align               | Modifier+S saves alignment, Modifier+←/→ changes Position, and Modifier+C opens the crop flow. Use 5 for Magnifier, +/− to zoom, and 0 to fit.                                                                                         |
| Annotate            | Modifier+S saves, Modifier+←/→ changes ROI, Modifier+A opens Analysis, and Modifier+T opens Tasks. In Segmentation, 1 selects Brush, 3 selects Smart point, and 4 selects Brush erase when using the brush. Shift+1–9 selects a label. |
| Analysis            | 1–9 selects an available result view, and Modifier+T opens Tasks.                                                                                                                                                                      |

In Align and Annotate, use ←/→, `[`/`]`, or `,`/`.` to step through frames.

## Run

```sh
LISCA_WORKSPACE=/path/to/workspace cargo run -p lisca-rune
```

Headless render on a machine without a display:

```sh
LISCA_WORKSPACE=/path/to/workspace cargo run -p lisca-rune -- --snap lisca-rune.png
```

`LISCA_WORKSPACE` remains useful for headless tests. Open and New in Assay use the
native folder picker, and Metadata uses the native acquisition picker. `rune`'s
`native-file-dialog` and `tooling` features are enabled in this member's manifest over the
workspace's validated revision; no local Rune path is added.

Run the installed executable with `--mcp` for a headless client session, or add
`--window` to open a shared window. Closing stdin ends the MCP process and its
window. Closing the window also ends its MCP process.

## State and tests

Routes and each stage own their state (`route.rs`, `workspace.rs`, `metadata.rs`,
`align.rs`, `annotate.rs`, `analysis.rs`, `tasks.rs`). Fencing tokens make late worker or
dialog answers harmless. `worker.rs` runs file/image/pipeline-planning work against the same
`NativeRuntime`; cheap scheduler reads and direct core writes stay in the owning stage.

`cargo test -p lisca-rune` drives the real Rune `Runtime` headlessly and writes real files:
the suite covers metadata save preserving unknown fields, lattice detection and bbox save, a
real crop, ROI frame annotation with a painted mask, analysis failure/retry paths, native
dialog fencing, every route's rendered tree, human/agent control conflicts, stdio MCP from the
desktop executable through shutdown, provider health with no key retention, and
signed update fixtures for equal/downgrade/malformed/bad-signature/dev-identity and a real
temp installation plan.

The window follows Rune's pinned revision and vendored patches in the root `Cargo.toml`;
`scripts/check-rune-pins.ts` fails when those pins drift apart.

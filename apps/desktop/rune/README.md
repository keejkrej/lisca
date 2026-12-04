# `lisca-rune`

LiSCA's pure-Rust desktop shell on [Rune](https://github.com/anomalyco/rune). One native
window, titled **LiSCA**, owns one `lisca_native::NativeRuntime` in process: the workspace
reader, the shared task scheduler, and its long-lived Tokio executor. No FFI, HTTP server,
Tauri IPC, or runtime-per-pane sits between the view and the core.

This is the packaged desktop shell. `scripts/package-lisca.ts` builds it into the
macOS `.app`/DMG, NSIS installer, or AppImage and wires signing and the update
feed. The control/MCP and inference capabilities here are native and real.

## Workflows

- **Assay** — open a workspace folder with Rune's native folder dialog (or
  `LISCA_WORKSPACE`), inspect the core's summary, and choose an `.nd2`/`.czi`/image folder
  source when the assay lacks one. Dialog answers are fenced by a request token.
- **Metadata** — read the complete canonical `assay.json`, edit it in a real text field,
  and save through `NativeInterface::save_assay`. Unknown fields and every assay variant
  survive because the UI never reduces the document to its summary.
- **Align** — scan the source, step positions/time/channels, map frame samples through an
  adjustable display contrast window, detect the lattice, choose Rect/Square/Hex, click a
  detected pattern to include or exclude it from the saved state, and publish bbox + align
  state through `save_bbox`. ROI crop starts on the shared runtime host; progress and
  cancellation poll the same host.
- **Annotate** — scan `roi/Pos{n}/index.json`, load ROI frames and annotations, edit
  workspace labels, paint or erase mask pixels with a tested brush, add Smart-segment
  foreground points, run the real SlimSAM path, and save mask PNG + JSON atomically. The
  Save control is attached only while the frame is dirty.
- **Analysis** — start the assay DAG, project real progress/errors, show the live task's
  steps, retry failed steps, cancel, and discover result files. Label-free inference reports
  the host's actual configuration; no labels are invented when no provider is configured.
- **Task Center** — one view of the shared scheduler for crop and analysis tasks: list,
  detail, cancel, dismiss, retry/cancel a step. Commands are the scheduler's typed
  transitions, so conflicts surface as errors.
- **Settings / workspace control** — shows the shared `WorkspaceControl` mode, agent name,
  active operation, revision, elapsed time, and the last transition's measured duration.
  Pause, Take over, Hand back, and Stop cancel a running crop/analysis when the control
  transition says so. The header carries the same live control summary. Rune writes use
  `Actor::Human`; an agent-owned workspace rejects them with the native typed conflict.
- **Settings / MCP** — the opt-in `lisca_control::McpServer` listener is off by default and
  binds only `127.0.0.1`. The port and bearer token are persisted in the app config folder
  (never a workspace), the status publishes the real bound URL and catalog version, and the
  client-config copy action includes the token only on explicit user action. It shares the
  exact same `ControlHost`/`Arc<NativeRuntime>` as the GUI.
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

## Run

```sh
LISCA_WORKSPACE=/path/to/workspace cargo run -p lisca-rune
```

Headless render on a machine without a display:

```sh
LISCA_WORKSPACE=/path/to/workspace cargo run -p lisca-rune -- --snap lisca-rune.png
```

`LISCA_WORKSPACE` remains useful for headless tests. Production routes do not depend on it:
the Assay stage and the header open the native folder/file dialogs. `rune`'s
`native-file-dialog` and `tooling` features are enabled in this member's manifest over the
workspace's validated revision; no local Rune path is added.

## State and tests

Routes and each stage own their state (`route.rs`, `workspace.rs`, `metadata.rs`,
`align.rs`, `annotate.rs`, `analysis.rs`, `tasks.rs`). Fencing tokens make late worker or
dialog answers harmless. `worker.rs` runs file/image/pipeline-planning work against the same
`NativeRuntime`; cheap scheduler reads and direct core writes stay in the owning stage.

`cargo test -p lisca-rune` drives the real Rune `Runtime` headlessly and writes real files:
the suite covers metadata save preserving unknown fields, lattice detection and bbox save, a
real crop, ROI frame annotation with a painted mask, analysis failure/retry paths, native
dialog fencing, every route's rendered tree, human/agent control conflicts, a real loopback
MCP tools/list and tools/call followed by shutdown, provider health with no key retention, and
signed update fixtures for equal/downgrade/malformed/bad-signature/dev-identity and a real
temp installation plan.

The window follows Rune's pinned revision and vendored patches in the root `Cargo.toml`;
`scripts/check-rune-pins.ts` fails when those pins drift apart.

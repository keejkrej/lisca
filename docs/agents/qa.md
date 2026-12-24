# Headless LiSCA QA

Run one suite on demand from the root of a trusted Linux checkout. An agent can invoke the same command as a person. The runner tests the current files, including uncommitted changes. It never schedules another run, fetches a branch or switches revisions.

```sh
scripts/qa/run smoke
```

The runner prints the absolute report path. Exit 0 means every required stage passed. Exit 1 means a stage failed, 2 means invalid arguments and 75 means the lock timed out. Treat any other nonzero exit, absent report or unfinished report as infrastructure failure. Never retry a failure away.

| Trigger                       | Command                                               | Coverage                                                                                                                                                                                                                           |
| ----------------------------- | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Pull request and push to main | Existing [Checks](../../.github/workflows/checks.yml) | Format, lint, types, unit and fullstack tests, native smoke, Rust, Windows scripts and container startup. No private inputs.                                                                                                       |
| On demand                     | `scripts/qa/run smoke`                                | Crop, segment and measure three sparse Pos67 time points, run Rune tests and render the desktop, build and drive Docker over loopback with Chromium, create new TIFF workspaces and verify [workflow assertions](workflow.md).     |
| On demand                     | `scripts/qa/run full`                                 | Smoke coverage with all 31 Pos67 time points, all archive checksums, formatting, client build, native rebuild and binding diff, Node/Bun smoke, required native fullstack tests, `pnpm run check` and locked Rust workspace tests. |
| On demand                     | `scripts/qa/run nd2`                                  | Read a mounted Nikon acquisition in Rune and the analysis pipeline. Compare selected crops and measurements with independent references.                                                                                           |
| On demand                     | `scripts/qa/run czi`                                  | Check a local static Zeiss acquisition from raw pixels through LNP binding results.                                                                                                                                                |

The full suite rebuilds the native addon and regenerates `packages/native/binding.d.ts`. If this declaration has staged or unstaged edits, the native build fails before it can overwrite them. Use a clean copy of the declaration for that check.

Rune uses headless rendering with software Vulkan. Chromium uses Playwright. No logged-in graphical session, display server or VM is required. These Linux checks do not exercise platform installers, OS file dialogs or Windows/macOS graphics drivers. Smoke and full do not require a network share. Only full checks the original archive inventory. ND2 and CZI are explicit opt-in commands.

## Bootstrap

Use the repository toolchain in [AGENTS.md](../../AGENTS.md) and Linux libraries from Checks. Install stable Rust with Clippy, Node 24, pnpm 12.5.1, Bun 1.3.14, Python 3.11+, uv, Mesa Vulkan drivers, GNU coreutils, flock, Git and local Docker with BuildKit. Use a virtual environment outside the checkout for Python packages. Warm dependency caches before requiring offline execution.

```sh
pnpm install --frozen-lockfile
cargo fetch --locked
uv venv --seed ~/.local/share/lisca-qa/venv
. ~/.local/share/lisca-qa/venv/bin/activate
python3 -m pip install Pillow playwright==1.61.0
python3 -m playwright install --with-deps chromium
uv run --no-project --with numpy==2.5.5 --with tifffile==2026.12.12 python -c 'import numpy, tifffile'
uv run --no-project --with numpy==2.5.5 --with tifffile==2026.12.12 --with pillow==13.0.0 --with openpyxl==3.1.5 python -c 'import PIL, openpyxl'
docker info
scripts/qa/test-run.sh
```

Keep the private archive at `~/data/lisca_fixture` or export `LISCA_FIXTURE_ROOT` to an absolute path. Its README covers the source archives. Smoke and full require `manifest.json`, `tiff.json`, `SHA256SUMS` and `raw/transfection`. Keep all private data, reports and screenshots outside Git, build contexts and public CI. The runner sources the optional trusted Bash file `~/.config/lisca-qa/environment` for exported PATH, fixture path, offline settings and host-specific `ORT_LIB_LOCATION`. Docker builds may need network access. Rerun bootstrap when dependency pins change.

## Acquisition replays

Smoke and full create TIFF workspaces from scratch alongside the numerical replay of the archived Pos67 configuration. Chromium starts with 22 TIFFs. The test edits the grid and excludes edge patterns, checks label persistence, then follows a measured point back to Annotate after exporting a PDF. Rune starts with 12 TIFFs and reopens the saved results after PDF export.

Keep the manifests under `${LISCA_FIXTURE_ROOT:-$HOME/data/lisca_fixture}`, outside the repository. A missing input fails the selected suite. Never substitute synthetic samples for an unavailable acquisition.

- **TIFF.** The private `tiff.json` pins the displayed measurements for Pos67, region 0. Use the reviewed `desktop_first_corrected` number for frame 0 and the `web_frame_6` object with integer fields `corrected`, `area`, `background` and `sum`. The two workflows use different grids. Verify baselines from the source pixels and masks before updating them.
- **ND2.** Mount the lab share read-only. The private `nd2.json` manifest is required for its pinned fit baseline. Set `source` and `reference` to the absolute paths of the Nikon file and independent TIFF position directory. `LISCA_QA_ND2` and `LISCA_QA_ND2_REFERENCE` override only those paths. The report fingerprints the effective paths together with the fit baseline. The transfection pipeline samples channels 0 and 1 at frames 0, 15, …, 180 from zero-based position 1 (position 2 in the UI). The 13 frames span 30 hours at the nominal 10-minute interval. The 144 automatically aligned regions form a software regression set independent of the manuscript’s selected regions. Rune verifies acquisition setup through Align. The native pipeline verifies 1,872 measurements, fit outcomes, spreadsheets and plots.
- **CZI.** Use the private `czi.json` manifest with the source hash, pixel offset, payload hash, spot coordinates, counts and intensities. Keep the uncompressed Gray16 acquisition beside it as `overview.czi`. This test uses one plane at one time, four fixed regions and the binding analysis. The test checks spot locations, totals and workbook values. It decodes the eight PNGs for renderability only. It does not cover a CZI time series.

## Compare and diagnose

Each run has a private directory under `${XDG_STATE_HOME:-$HOME/.local/state}/lisca-qa/runs`. The runner removes directories after 30 days and serializes concurrent runs. Capture the physical directory before replaying.

```sh
state="${XDG_STATE_HOME:-$HOME/.local/state}/lisca-qa"
prior=$(readlink -f "$state/latest-smoke")
scripts/qa/run smoke
python3 scripts/qa/report.py compare "$prior/report.json" "$state/latest-smoke/report.json"
```

Compare exits 0 only for matching successful outcomes with a fixture fingerprint. It compares suite, fixture fingerprint (archive checksum list plus TIFF baseline, or acquisition manifest), stage outcomes, workflow IDs and measurement counts. It reports source commits and dirty flags separately so agents can compare two revisions. Times, run directories and screenshots are diagnostics. For exact replay, use the same clean Git revision and fixture fingerprint. Only a full run verifies the whole archive. A failed stage records its exit code and relative log path, with 124 indicating a timeout. Check that log before rerunning. The isolated `test-run.sh` exercises orchestration with stub stages, including both suite selections, a deliberate failing stage, comparison and testing local edits.

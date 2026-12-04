# ADR-0035: One LiSCA app replaces Studio, Aligner, and Annotator

- **Status:** accepted
- **Date:** 2026-12-04
- **Supersedes:** [ADR-0001](0001-app-shapes.md), [ADR-0019](0019-desktop-owned-mcp.md), [ADR-0025](0025-cross-app-agent-and-label-free-parity.md)

## Decision

The user confirmed that LiSCA ships as **one app** before 1.0. There is no Studio, Aligner, or Annotator product. The app is named LiSCA, and Assay, Metadata, Align, Annotate, and Analysis are stages inside it.

The clean break is deliberate:

- The app lives in `apps/web` (Effect UI), `apps/server` (Axum), and `apps/desktop` (Tauri), published as `@lisca/web`, `@lisca/server`, and `@lisca/desktop`. The Rust app server crate is `lisca-app`.
- The web UI listens on 18767 and its server on 19767. The fixture mock listens on 18777 with its server on 19777.
- The package scripts are `pnpm dev`, `pnpm dev:desktop`, `pnpm dev:mock`, `pnpm serve`, and `pnpm dist`.
- Desktop releases use `lisca-vX.Y.Z` tags, the `lisca-update` feed, and `scripts/get-lisca.sh` / `scripts/get-lisca.ps1`.
- The same LiSCA updater manifest is also published to the legacy `studio-update` feed so installed Studio desktop clients can discover and download the LiSCA release. This is a release-publication exception only: it carries no `studio-v*` version, no Studio build, and no Studio product.
- Migration keeps the `com.lisca.app` identity and the `lisca-update` feed; the mirrored `studio-update` manifest is the only legacy path. Old macOS and Linux Studio installs replace themselves through their normal updater path. The Windows NSIS installer puts LiSCA alongside Studio because the product name and bundle identity changed, so the user launches LiSCA and removes the old Studio app and shortcut by hand to stop the old client's update prompts.
- The app API groups routes under `/app/*`, and contract MCP tools use the `app_*` prefix.
- The desktop keeps the MCP server decision from [ADR-0019](0019-desktop-owned-mcp.md): off by default, loopback-only, bearer-token protected. The per-app MCP ports in that ADR are retired.
- Workspace, `assay.json`, and results schemas do not change. Sibling assay repositories keep their ownership boundaries.

Apart from that temporary updater-feed mirror, there are no compatibility aliases, no redirects, and no data migrations for the old product names, routes, HTTP surface, or local state. User preferences and recent-session UI state may reset after the rename. That reset is acceptable.

## Why

Maintaining three products was rejected for the pre-1.0 product: shared code already made Studio compose the Align and Annotate stages, so the extra packages, release trains, ports, update feeds, and cross-app parity rules bought separation without a distinct user job. One app removes three release trains and the cross-app agent and label-free rules in [ADR-0025](0025-cross-app-agent-and-label-free-parity.md), and it removes the single-page-app asymmetry in [ADR-0001](0001-app-shapes.md).

A pre-1.0 clean break is cheaper than carrying two naming systems. Compatibility aliases would keep the three-product model alive in scripts, routes, settings, and docs while adding no user value.

The user chose the Windows side-by-side result over restoring the old bundle identity or shipping a second package. The pre-1.0 installed base is tiny, so one manual cleanup step costs less than carrying the old identity into LiSCA or maintaining two installer identities. Side-by-side installs are an accepted migration cost, not a second product.

## Consequences

- `apps/{web,server,desktop}` and `@lisca/{web,server,desktop}` are the only product app paths and package names.
- The release procedure has one tag family and one updater manifest. The manifest is mirrored to `studio-update` only until users remove their old Studio installs.
- Windows migration is manual: LiSCA and Studio sit side by side until the user deletes the old Studio app and shortcut. macOS and Linux replace the old app through their normal updater path.
- Documentation, scripts, and settings use LiSCA stage names, never product names, for Align and Annotate.
- Old local session state, old route prefixes, and old script names stop working after the change. They are not shimmed; preferences and recent sessions may reset.
- Workspace, assay, and results files stay compatible.
- Historical release tags, changelogs, and superseded ADR text stay as facts.

## Looks like a bug when

- A build, script, route, release, or doc reintroduces `apps/studio`, `apps/aligner`, `apps/annotator`, or the `@lisca/studio-*`, `@lisca/aligner-*`, and `@lisca/annotator-*` package names.
- A new compatibility alias, redirect, or migration preserves an old product name or route. The temporary `studio-update` manifest mirror is the only exception.
- The app calls itself Studio, Aligner, or Annotator in user-facing copy, logs, MCP tool names, or settings.
- A release uses `studio-v*`, `aligner-v*`, or `annotator-v*`, or publishes an updater feed other than `lisca-update` or the temporary `studio-update` mirror.
- Documentation promises an in-place Windows upgrade or one install per machine before the old Studio app is removed. Only macOS and Linux update in place.

# ADR-0037: Native delivery cutover — no Axum/Tauri fallback

- **Status:** accepted
- **Date:** 2026-12-04
- **Supersedes:** [ADR-0002](0002-hosted-http-desktop-ipc.md), [ADR-0030](0030-webmcp-contract-adapter.md), and the fallback/packaging clauses of [ADR-0036](0036-bun-effect-native-fullstack.md)
- **Related:** [ADR-0033](0033-effect-ui-frontend.md), [ADR-0035](0035-one-lisca-app.md)

## Decision

The user fixed the transition target. LiSCA ships one native stack, not a native
slice beside a legacy product:

- **Web and LAN:** one Bun + Effect fullstack host. It renders the product,
  serves its own browser transport, and builds its client with `Bun.build`.
  There is no `apps/web` SPA dist, no Axum `lisca-server`, no Vite dev server,
  and no OpenAPI-compatible `/app`, `/align`, `/annotate`, `/fs`, `/tasks`,
  `/profile`, or `/memory` surface. The retired HTTP recents endpoints are not
  reimplemented; the product keeps workspace, assay, alignment, annotation,
  analysis, task, and file state.
- **Desktop:** one pure-Rust Rune shell. It links `lisca-native` in process. It
  does not use Tauri IPC, a webview, an embedded Axum router, or a generated
  OpenAPI client. Desktop packaging and the updater are native Rust plus the
  host packaging script.
- **Native core and adapters:** `crates/lisca-native` stays transport-free.
  `crates/lisca-napi` is the only Node-API boundary, used by the Bun/Node
  `@lisca/native` loader. Rune consumes the core directly. There is no second
  native implementation and no HTTP mirror between them.
- **One addon artifact:** the fullstack, scripts, and tests load the locally
  built `lisca_napi.<platform>-<arch>.node`. No registry prebuild,
  optional-dependency download, or Tauri sidecar is introduced.
- **Scope split:** Rust owns scientific computation, workspace and assay
  invariants, stage semantics, source decoding, and task execution. Bun/Effect
  owns generic HTTP, rendering, browser transport, and non-scientific product
  state. Rune owns the native window and direct calls into the core. Neither
  TypeScript layer re-derives assay science, and Rust does not re-derive the
  page model.
- **MCP:** the derived `@lisca/mcp` package and its OpenAPI-generated tool
  catalog are retired. Native control and any future agent surface are owned by
  the native core/control crate, not by a second host process that mirrors a
  legacy HTTP document. Hosted LiSCA registers a read-only workflow subset with
  the browser's WebMCP API. It takes tool descriptors from `lisca-control` and
  calls the same filesystem-scoped product APIs as the web UI. The MCP client
  launches the installed desktop binary with `--mcp` to reach native control over
  stdio. This command runs independently of the desktop window and opens no TCP
  listener. It supersedes the desktop MCP transport in ADR-0035.
- **Delivery:** Docker runs the Bun host on loopback behind a same-container
  nginx listener. Nginx proxies the whole product to Bun; it does not serve an
  SPA, synthetic `/index.html`, or retired protocol prefixes. The desktop
  release builds the Rune binary and packages it natively. Updater payloads are
  signed by the Rust `lisca-sign` binary in `crates/lisca-updater`, which reads
  the existing Tauri environment variable names and writes the same Base64
  Minisign `.sig` files the feed already verifies. The removed
  `@tauri-apps/cli` is not a release dependency.

## Why

Keeping the fallback made every seam ambiguous: two frontends, two transports,
two packaging paths, two agent catalogs, and two definitions of "the app" could
drift while both claimed to ship. A pre-1.0 clean cut is cheaper than preserving
compatibility aliases the user did not ask for. The native core already owns the
operations that must be identical across web, LAN, and desktop; the host-specific
adapters are thin by design.

The Tauri CLI was only needed for signing after Rune replaced the Tauri bundle.
Replacing that one command with a Rust signer keeps the released public key and
feed format, removes a large unused JavaScript dependency, and makes the signing
path testable without an external secret.

## Migration

The source cutover is atomic in outcome but is landed by separate workers:
legacy source directories, the Axum server, the Tauri shell, the old TypeScript
app, and the old package are deleted; root workspace membership and dependency
pins are removed only after those paths are gone. Until that final cleanup, no
new code may call the legacy paths, and no doc may present them as a supported
entry point. The final root `Cargo.toml` contains only the native core, adapter,
runtime, control, updater, app server host, Rune, and shared workspace crates.

## Consequences

- `pnpm dev`, `pnpm dev:mock`, `pnpm serve`, and `pnpm build` use the Bun
  fullstack host. `pnpm dev:desktop` is a Rune `cargo run`.
- Docker exposes one nginx listener. Bun listens only on `127.0.0.1`; LAN access
  comes from nginx, not from a wildcard Bun bind.
- Workspace, `assay.json`, alignment, annotation, and analysis file formats do
  not change. The `/root/workspace`, `/root/source`, `/root/.lisca`, and
  `/root/.cache` volume layout stays the documented Docker host layout.
- Existing Studio installs keep discovering LiSCA through the mirrored
  `studio-update` manifest. That is a release-publication exception, not a
  second app, and it does not restore Studio routes or tags.
- Historical ADRs, release notes, and old tags stay as facts.

## Validation pointers

- `pnpm check:contracts` runs `scripts/check-native-interface.ts`: generated
  bindings, loader exports, and `INTERFACE_VERSION` must agree.
- `pnpm test:fullstack` with `LISCA_REQUIRE_NATIVE=1` covers the real addon and
  the Bun browser transport. `pnpm native:smoke` covers Node and Bun addon
  loading against a generated frame and lattice.
- `cargo test -p lisca-updater` covers generated-key → sign → verify, encrypted
  keys, tamper rejection, and the native CLI.
- `docker build -f docker/Dockerfile .` is the image check. Packaging checks run
  on their native runners; this ADR does not claim Linux or Windows packaging
  was exercised on a developer macOS machine.

## Looks like a bug when

- A command, workflow, Dockerfile, or doc starts `lisca-server`, serves
  `apps/web/dist`, proxies `/app/*` or `/profile/*`, or calls `tauri build`.
- A release still resolves `@tauri-apps/cli`, a Tauri bundle, or a Tauri updater
  config instead of `scripts/package-lisca.ts` and `lisca-sign`.
- The Bun host binds a wildcard address, or nginx forwards a retired protocol
  prefix instead of the product root.
- A second derived MCP/OpenAPI catalog reappears, or a profile/memory HTTP
  recents endpoint is revived.
- `@lisca/native` is replaced by a prebuilt download or a second native adapter.

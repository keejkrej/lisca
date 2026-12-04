# Bun fullstack product host

A Bun host that serves the consolidated LiSCA product through Effect SSR and
hydrates the same root and routes in the browser. The product owns one host:
Metadata, Align, Annotate, Analysis, and workspace results all run through the
same `@lisca/web-app` root and `FullstackApi` port.

## Routes

| Path                                                                               | Purpose                                                          |
| ---------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `/`                                                                                | Redirects to the workspace/assay stage                           |
| `/assay?workspace=<path>`                                                          | Workspace overview and stage entry                               |
| `/metadata?workspace=<path>`                                                       | Hydrated Metadata editor                                         |
| `/align?workspace=<path>`                                                          | Align stage                                                      |
| `/annotate?workspace=<path>`                                                       | Annotate stage                                                   |
| `/analysis?workspace=<path>`                                                       | Analysis and result inspection                                   |
| `/client.js`                                                                       | Bun-built browser bundle for the same root and routes            |
| `GET /api/workspace`                                                               | Browser transport: workspace overview                            |
| `GET/POST /api/assay`                                                              | Browser transport: complete `assay.json` read and validated save |
| `GET /api/source`                                                                  | Browser transport: source axes and display labels                |
| `GET /api/host/list`                                                               | Browser transport: Bun host directory listing                    |
| `POST /api/host/create`                                                            | Browser transport: Bun host directory creation                   |
| `GET /api/frame`                                                                   | Browser transport: one frame as the binary `LSF1` container      |
| `GET /api/files`                                                                   | Workspace-scoped result file download                            |
| `/api/align/*`, `/api/crop/*`, `/api/analysis/*`, `/api/annotate/*`, `/api/tasks*` | Stage and task transport                                         |

Everything is under the product's own root or `/api`. The host never serves a
Vite SPA, calls `/app/*`, uses Tauri IPC, or mirrors a generated OpenAPI client.

## Filesystem access policy

The host has no authentication and reads caller-selected paths, so every path
that reaches `node:fs`, `Bun.file`, or native code from a request is
`realpath`-resolved (symlinks included) and checked against an allowlist:

- `LISCA_FS_ROOTS` (path-delimiter separated, for example
  `/root/workspace:/root/source`) is authoritative when set. The Docker image
  and `docker-compose.yml` set it to the two bind mounts.
- Without it, development allows the system temp directory and the current
  working directory only. Home directories, `/etc`, and `/` are not included;
  set `LISCA_FS_ROOTS` for a different local root.
- `GET /api/files` requires both `workspace` and the final file to resolve inside
  the same allowed workspace. The `workspace` query value never becomes a root.
- Source, workspace, align save, crop, analysis, annotate, and host-create paths
  use the same guard in `native-api.ts`. The source path persisted inside
  `assay.json` (`data.path` for folder, ND2, and CZI) is validated before
  analysis/crop planning and rejected on a direct assay save, so a hand-edited
  document cannot bypass the query-root checks. Host directory browsing is
  confined to the roots when `LISCA_FS_ROOTS` is set.

Tests inject roots through `makeHandler(..., { fsRoots })` or
`layerNativeApiWith(binding, policy)` instead of widening the default.

## Run and test

```sh
cd apps/server
bun run dev:fullstack      # watch mode, 127.0.0.1:18867 (LISCA_FULLSTACK_PORT)
bun run start:fullstack    # one process
bun run test:fullstack     # deterministic Bun test entrypoint
bun run typecheck:fullstack
```

`@lisca/native` must be built first, from the repository root:

```sh
pnpm native:build
```

CI runs with `LISCA_REQUIRE_NATIVE=1`, so a missing addon fails instead of
skipping. Without the addon the host still starts and the page shows a typed
`NativeUnavailable` failure. It never renders invented data.

## Architecture

- `packages/web-app/src/fullstack` holds the product root, routes, pages,
  Models, Queries, Commands, and Subscriptions. The Bun host and the browser
  import the same definitions. `apps/server/src/fullstack/shared.ts` is the one
  adapter seam; `@lisca/web-app` and `@lisca/instrument` are declared workspace
  dependencies.
- `FullstackApi` is the one port. `apps/server/src/fullstack/native-api.ts`
  implements it with `@lisca/native` and Bun/Node filesystem code.
  `packages/web-app/src/fullstack/http-api.ts` implements the same methods for
  the browser over the host's own JSON and binary endpoints.
- No module singleton registry, no cross-request controller state, and no
  browser storage read during server init. The server's renderer state is
  serialized into `#state`; hydration adopts it. `client.js` is built from
  `apps/server/src/fullstack/client-entry.ts` with `Bun.build` and hydrates
  `#app` with `BrowserRouter` plus the HTTP port.
- Metadata keeps the complete document in the Query result and the editable
  form in the component Model. Save commands serialize the canonical contract
  and reject invalid documents before calling the host. A missing native save
  is a typed `NativeUnavailable`, never a fake success.
- Source inspection, workspace summaries, frames, and host directory browsing
  are real host operations. Frame pixels stay a client-only binary container;
  they are not part of the HTML JSON state.

## Promoted stages

- Metadata: full document read/edit/save.
- Align: real source/frame navigation, client-side raw frame display, detect
  grid with CSV identity, grid/drift/contrast/exclusion Model state, save bbox
  - align state, crop inspect/start/progress/cancel.
- Annotate: native ROI scan, labels load/create/delete persisted, ROI frame
  binary transport, PNG mask decode/encode, brush/eraser/opacity/undo Model
  state, atomic annotation save, SSR hydration and click tests.
- Analysis/Tasks: analysis start and progress over the shared native runtime
  host, task list/detail/cancel/dismiss and step cancel/retry, result manifest
  links with PNG/SVG previews through the workspace-scoped Bun file route.

## Known gaps

- Smart segment prompts are wired to native `smartSegment`; the controlled
  fixture returned a matching-dimension mask on this run. Model availability is
  still environment-dependent and an absent model surfaces the native first-line
  error rather than a fake mask.
- Variation/log-std exclusion runs the existing TypeScript algorithm over raw
  frame pixels with the real instrument dialog, threshold preview, edge merge,
  cancel/apply, and the filtered bbox CSV.
- A controlled 32x32, two-Position, six-frame `skipSegment` transfection fixture
  now completes real native crop + analysis and writes result artifacts.
- Result previews cover PNG/SVG and safe CSV/PDF downloads; old chart/PDF
  composition surfaces are not ported.
- The CSS in `document.ts` is a small functional stylesheet, not the Tailwind
  product theme. Visual parity is not claimed here.

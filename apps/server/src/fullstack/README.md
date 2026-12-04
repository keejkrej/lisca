# Native fullstack slice

A Bun host that renders one real LiSCA workspace page with Effect SSR and reads
its data from the LiSCA native core through `@lisca/native`.

## Routes

| Path                                     | Purpose                                                     |
| ---------------------------------------- | ----------------------------------------------------------- |
| `GET /native-fullstack?workspace=<path>` | Server-rendered workspace/assay preview                     |
| `GET /native-fullstack/api/workspace`    | Browser transport: the same report as JSON                  |
| `GET /native-fullstack/api/frame`        | Browser transport: one frame as the binary `LSF1` container |

Everything is under `/native-fullstack`, so the Axum app server's `/app/*`
surface keeps its behavior. This slice never calls `/app/*`.

## Run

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
# equivalently: pnpm --filter @lisca/native build:native
```

Without the addon the host still starts and the page shows a typed
`NativeUnavailable` failure. It never renders invented data.

## Architecture

- `workspace/port.ts` is the one seam to the core (`WorkspaceReader`).
- `workspace/native-layer.ts` calls `@lisca/native` and validates every
  returned value with Effect Schema. The core owns workspace layout,
  `assay.json` parsing, stage detection, and frame decoding.
- `workspace/http-layer.ts` implements the same port over the slice's own JSON
  and binary endpoints. It is not a mirror of the Rust OpenAPI document.
- `queries/read-workspace-report.ts` is the `Query` the page shows; SSR runs
  it within the render budget.
- `pages/native-workspace-page.ts` is the page; `app.ts` and `routes.ts` hold
  the root and the route union.
- `server.ts` composes the SSR page (`layerHttp` + `HtmlServer.renderToHtml`)
  with the transport routes.

## Scope

This is the SSR half of the slice only. The page has no Commands and no
Subscriptions, and there is no `client.js`; hydration, the browser Router, and
the browser `@effect/ui` mount are not wired. The browser transport Layer and
its endpoints are implemented and tested, so a hydration entry can provide
`layerHttp` without changing the page. The existing single-page app in
`apps/web` is untouched and is not migrated.

# @lisca/contracts

Single source of truth for the TypeScript wire and on-disk assay contracts
shared by the Bun + Effect fullstack host and its browser transport. **Effect
Schema** defines the types, and the package exports them directly. There is no
generated OpenAPI document, typify pipeline, or Rust wire mirror
([ADR-0037](../adr/0037-native-delivery-cutover.md)).

## Layout

| File / directory      | Role                                                                     |
| --------------------- | ------------------------------------------------------------------------ |
| `src/schema/`         | Wire schemas by domain (`shared`, `host`, `align`, `annotate`, `app`, …) |
| `src/assay.schema.ts` | Canonical schemas for the on-disk `assay.json` contract                  |
| `src/assay-ui.ts`     | Wizard / app UI assay types (not wire protocol)                          |
| `src/assay.ts`        | Barrel for `@lisca/contracts/assay` subpath                              |
| `src/decode.ts`       | Schema decode helpers                                                    |

## Import paths

- **`@lisca/contracts`** — wire types, decode, on-disk assay schema symbols re-exported from `assay.schema.ts`.
- **`@lisca/contracts/assay`** — wizard constants and UI types (`ASSAY_TYPE`, the `*BasicInfoStep*` and `*AssayJson` types, etc.).

Client-side frame decoding types (`FrameResult`, `PixelArray`) live in **`@lisca/utils`**, not contracts.
Canvas status lives in **`@lisca/ui-headless`**; `HostFilePickerMode` lives in **`@lisca/utils`**.

## Contract checks

Contracts are hand-authored TypeScript. `pnpm run check:contracts` runs
`scripts/check-native-interface.ts` (generated bindings, loader exports, and
`INTERFACE_VERSION` must agree) and the `@lisca/contracts` tests.

Rust DTOs are hand-written and versioned in
`crates/lisca-runtime/src/dto.rs`. Change a wire shape by adding a `*V2` type and
bumping the interface version; do not regenerate Rust from TypeScript.

After changing a schema, run `pnpm run check:contracts` and `cargo test -p lisca`
(the domain tests lock the key wire shapes).

## Conventions

- **Never hand-write a TS wire type.** Export `type X = typeof XSchema.Type`.
- Keep on-disk `assay.json` schemas compatible with existing workspaces.
- Native failures stay tagged error DTOs; never encode a failure as a successful
  page value.

## Transport and style

- **Native transport, not an OpenAPI mirror:** the Bun + Effect fullstack serves its own root product routes; the Rune desktop calls `lisca-native` in process. There is no Axum `/app/*` transport or generated-client compatibility promise (ADR-0037). Workspace images and frames use the fullstack binary/file routes.
- **Long-running Tasks** (ROI crop, Analysis run): the fullstack host exposes task, crop, and analysis progress through its own routes. Clients do not poll the retired Axum endpoints.
- **Connection health:** the app injects its host-port `userHomeDirectory()` probe into `ShellServerProvider`; the shell does not call `fetch` itself.
- **API style:** typed action-oriented HTTP RPC (named endpoints like `/api/align/detect`), not REST resources and not a separate RPC framework.

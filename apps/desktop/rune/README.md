# `lisca-rune`

The first vertical slice of LiSCA's pure-Rust desktop shell. One native window, titled
**LiSCA**, reads a workspace through [`lisca-native`](../../../crates/lisca-native) in
process and shows its assay, pipeline stage, sample count, ROI counts, and image source.
No FFI, HTTP server, or Tauri IPC sits between the window and the core.

This is not the full desktop migration. `apps/desktop/src-tauri` keeps shipping.

```sh
LISCA_WORKSPACE=/path/to/workspace cargo run -p lisca-rune
```

Headless render, for a machine without a display (the debug profile carries Rune's tooling):

```sh
LISCA_WORKSPACE=/path/to/workspace cargo run -p lisca-rune -- --snap lisca-rune.png
```

The window follows Rune's pinned revision and vendored patches in the root `Cargo.toml`;
`scripts/check-rune-pins.ts` fails when those pins drift apart.

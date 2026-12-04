# Copilot review instructions

LiSCA is a pnpm/Bun and Cargo monorepo: one Bun + Effect fullstack host and one
pure-Rust Rune desktop shell. `AGENTS.md` (symlinked as `CLAUDE.md`) holds the full
repository guidelines; `docs/adr/` records deliberate choices.

When reviewing a pull request, prioritize correctness bugs and regressions over style. Formatting
and lint are enforced by CI (`pnpm run fmt:check`, `pnpm run check`), so do not comment on them.

Flag in particular:

- Behavior that contradicts an accepted ADR in `docs/adr/` (for example: the Bun host binds
  loopback only and nginx is the Docker listener; Rune calls the native core in process; there is
  no Axum/Tauri fallback). Cite the ADR.
- `fetch` called from UI components; network access belongs in `@lisca/client`.
- Native interface changes that skip `scripts/check-native-interface.ts` or change
  `INTERFACE_VERSION` without a new DTO version.
- A new docker proxy prefix. `docker/nginx.conf.template` forwards only `/` to the Bun host;
  retired Axum namespaces must not return.
- Behavior changes without a focused regression test (Vitest `*.test.ts(x)`, Rust
  `crates/<crate>/tests/`, Python `python/tests/test_*.py`).
- Desktop release manifests whose versions drift from the shared release version
  (`docs/agents/releases.md`).

Keep comments specific: name the file and line, the failing scenario, and a suggested fix.

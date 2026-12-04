"use strict";

// Resolve the locally built Node-API addon. The artifact is never committed:
// `pnpm --filter @lisca/native build:native` produces it next to this file.

const { existsSync } = require("node:fs");
const { join } = require("node:path");

/** Build platform/arch key, matching the name written by scripts/build.mjs. */
function platformKey() {
  return `${process.platform}-${process.arch}`;
}

/**
 * Absolute path to the addon to load.
 *
 * Precedence:
 * 1. `LISCA_NATIVE_LIBRARY` (development and tests; a `.node` addon or a raw
 *    `.dylib`/`.so`/`.dll` cargo artifact).
 * 2. `lisca_napi.<platform>-<arch>.node` built into this package.
 * 3. `lisca_napi.node` (a single local artifact).
 */
function resolveLibraryPath() {
  const override = process.env.LISCA_NATIVE_LIBRARY;
  if (override !== undefined && override.trim() !== "") {
    const path = override.trim();
    if (!existsSync(path)) {
      throw new Error(`LISCA_NATIVE_LIBRARY does not exist: ${path}`);
    }
    return path;
  }

  const candidates = [`lisca_napi.${platformKey()}.node`, "lisca_napi.node"];
  for (const candidate of candidates) {
    const path = join(__dirname, candidate);
    if (existsSync(path)) {
      return path;
    }
  }

  throw new Error(
    `@lisca/native has no built addon for ${platformKey()}. ` +
      "Run `pnpm --filter @lisca/native build:native`, or set LISCA_NATIVE_LIBRARY to a .node/.dylib/.so path.",
  );
}

/**
 * Load the addon at `path`.
 *
 * `require` only accepts a `.node` addon, so a raw cargo `cdylib` copied out of
 * `target/` (`.dylib` on macOS, `.so` on Linux, `.dll` on Windows) is opened
 * with `process.dlopen` instead.
 */
function loadNativeModule(path) {
  if (path.endsWith(".node")) {
    return require(path);
  }
  const module = { exports: {} };
  process.dlopen(module, path);
  return module.exports;
}

module.exports = { loadNativeModule, platformKey, resolveLibraryPath };

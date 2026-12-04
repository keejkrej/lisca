import { existsSync } from "node:fs";
import { resolve } from "node:path";

import { loadNativeModule } from "../resolve-library.cjs";
import { assertStringTableAligned } from "./macho.mjs";

// Verify a built addon before a caller trusts it. On macOS the check starts with
// the Mach-O `LC_SYMTAB` string-pool alignment because that is what dyld refuses
// at dlopen time, then actually loads the image and calls `interfaceVersion()`.
// A missing artifact is always an error; this must never pass by skipping.

/**
 * @param {string} path `.node` addon or raw cargo `.dylib`/`.so`/`.dll`.
 * @param {{ platform?: NodeJS.Platform, expectedInterfaceVersion?: number }} [options]
 * @returns {number} the loaded interface version
 */
export function verifyArtifact(
  path,
  { platform = process.platform, expectedInterfaceVersion = 2 } = {},
) {
  // `require` inside resolve-library.cjs resolves against that module's folder;
  // callers may pass a path relative to their own cwd.
  path = resolve(path);
  if (!existsSync(path)) {
    throw new Error(`native artifact does not exist: ${path}`);
  }

  if (platform === "darwin" && path.endsWith(".node")) {
    assertStringTableAligned(path);
  }

  const native = loadNativeModule(path);
  const version =
    typeof native.interfaceVersion === "function" ? native.interfaceVersion() : undefined;
  if (version !== expectedInterfaceVersion) {
    throw new Error(
      `${path}: loaded but interfaceVersion() is ${String(version)}, ` +
        `expected ${expectedInterfaceVersion}`,
    );
  }
  return version;
}

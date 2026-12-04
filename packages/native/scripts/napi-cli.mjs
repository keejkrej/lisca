import { createRequire } from "node:module";
import { dirname, join } from "node:path";

const CLI_PACKAGE = "@napi-rs/cli";

/**
 * Resolve the JavaScript entry point of `@napi-rs/cli`.
 *
 * The `node_modules/.bin/napi` files are platform shims (a POSIX shell script,
 * a Windows `.cmd`/`.ps1`), and an extensionless shim cannot be spawned
 * reliably on Windows. Resolve the package's declared `bin.napi` instead and
 * run it with `process.execPath`.
 *
 * Throws when the package is missing: a fallback that skips declaration
 * generation would leave `binding.d.ts` stale while the build reports success.
 */
export function resolveNapiCli({
  requireFrom = import.meta.url,
  searchPaths = [process.cwd()],
} = {}) {
  const require = createRequire(requireFrom);
  let manifestPath;
  try {
    manifestPath = require.resolve(`${CLI_PACKAGE}/package.json`, { paths: searchPaths });
  } catch (cause) {
    throw new Error(
      `${CLI_PACKAGE} is not installed; run \`pnpm install\` at the repository root ` +
        `before building the native addon (${cause instanceof Error ? cause.message : cause})`,
    );
  }

  const manifest = require(manifestPath);
  const bin = manifest.bin;
  const entry =
    typeof bin === "string"
      ? bin
      : typeof bin === "object" && bin !== null
        ? bin["napi"]
        : undefined;
  if (typeof entry !== "string" || entry.length === 0) {
    throw new Error(`${CLI_PACKAGE} package.json does not declare a \`napi\` bin entry.`);
  }
  return join(dirname(manifestPath), entry);
}

/** The napi CLI arguments this package builds with. */
export function napiBuildArgs({ manifestPath, outputDir, dts }) {
  return [
    "build",
    "--manifest-path",
    manifestPath,
    "--output-dir",
    outputDir,
    "--platform",
    "--release",
    "--dts",
    dts,
    "--no-js",
  ];
}

/** A portable spawn plan: the CLI JS entry run by the current Node executable. */
export function napiInvocation({ cli, manifestPath, outputDir, dts }) {
  return {
    command: process.execPath,
    args: [cli, ...napiBuildArgs({ manifestPath, outputDir, dts })],
  };
}

/**
 * Environment for the napi CLI (and the cargo it spawns).
 *
 * Cargo's release profile defaults to `strip = "debuginfo"`. On macOS rustc does
 * that strip in place with LLVM's Mach-O rewriter, which leaves
 * `LC_SYMTAB.stroff` only 4-byte aligned; macOS 26/27 dyld then refuses the
 * addon with `mis-aligned LINKEDIT string pool` (llvm/llvm-project#203680,
 * rust-lang/rust#157750). Apple's linker already pads the string pool, so skip
 * rustc's rewriter and let the linker output stand. Only macOS is affected.
 */
export function releaseEnv({ platform = process.platform, env = process.env } = {}) {
  if (platform !== "darwin") {
    return env;
  }
  return { ...env, CARGO_PROFILE_RELEASE_STRIP: "none" };
}

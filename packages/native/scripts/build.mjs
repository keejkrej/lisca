import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { verifyArtifact } from "./artifact.mjs";
import { napiInvocation, releaseEnv, resolveNapiCli } from "./napi-cli.mjs";

// Build the local Node-API addon and regenerate binding.d.ts next to this
// package. Artifacts are gitignored; nothing here references npm/registry
// prebuilds.

const here = dirname(fileURLToPath(import.meta.url));
const packageDir = resolve(here, "..");
const repoRoot = resolve(packageDir, "..", "..");
const platform = `${process.platform}-${process.arch}`;
const output = join(packageDir, `lisca_napi.${platform}.node`);
const manifest = join(repoRoot, "crates", "lisca-napi", "Cargo.toml");

if (!existsSync(manifest)) {
  throw new Error(`missing ${manifest}`);
}

mkdirSync(packageDir, { recursive: true });

// Resolve the CLI's real JS entry rather than a `node_modules/.bin` shim, which
// is a POSIX shell script here and a `.cmd`/`.ps1` on Windows. Missing
// @napi-rs/cli is fatal: skipping typegen and exiting 0 would silently leave
// binding.d.ts stale.
const cli = resolveNapiCli({ searchPaths: [packageDir, repoRoot] });
const { command, args } = napiInvocation({
  cli,
  manifestPath: manifest,
  outputDir: packageDir,
  dts: "binding.d.ts",
});
const result = spawnSync(command, args, {
  cwd: packageDir,
  stdio: "inherit",
  env: releaseEnv(),
});
if (result.error) {
  throw result.error;
}
if (result.status !== 0) {
  process.exit(result.status ?? 1);
}

// `--dts` is not advisory: a build that skips typegen must fail here instead of
// leaving callers on a stale declaration file.
const declarations = join(packageDir, "binding.d.ts");
if (!existsSync(declarations)) {
  throw new Error(`napi build completed without writing ${declarations}`);
}

// `napi build --platform` names the artifact with the full Rust triple on some
// platforms (`lisca_napi.linux-x64-gnu.node`, `lisca_napi.win32-x64-msvc.node`).
// Normalize it to the `lisca_napi.<os>-<arch>.node` name the loader resolves.
if (!existsSync(output)) {
  const built = readdirSync(packageDir)
    .filter((name) => name.startsWith("lisca_napi") && name.endsWith(".node"))
    .map((name) => join(packageDir, name))
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  if (built.length === 0) {
    throw new Error(`build did not produce a lisca_napi .node in ${packageDir}`);
  }
  copyFileSync(built[0], output);
  console.log(`normalized ${built[0]} -> ${output}`);
}
// A build that writes an addon dyld cannot load is not a successful build.
// Verify the Mach-O string-pool alignment (the macOS 26/27 failure mode) and
// actually dlopen the addon before reporting success.
if (process.platform === "darwin") {
  verifyArtifact(output);
}
console.log(`wrote ${output}`);

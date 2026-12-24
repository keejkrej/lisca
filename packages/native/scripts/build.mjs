import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, renameSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { napiInvocation, releaseEnv, resolveNapiCli } from "./napi-cli.mjs";

// Build the local Node-API addon and regenerate binding.d.ts next to this
// package. Artifacts are gitignored; nothing here references npm/registry
// prebuilds.

const here = dirname(fileURLToPath(import.meta.url));
const packageDir = resolve(here, "..");
const repoRoot = resolve(packageDir, "..", "..");
const platform = `${process.platform}-${process.arch}`;

const manifest = join(repoRoot, "crates", "lisca-napi", "Cargo.toml");

if (!existsSync(manifest)) {
  throw new Error(`missing ${manifest}`);
}

// Resolve the CLI's real JS entry rather than a `node_modules/.bin` shim, which
// is a POSIX shell script here and a `.cmd`/`.ps1` on Windows. Missing
// @napi-rs/cli is fatal: skipping typegen and exiting 0 would silently leave
// binding.d.ts stale.
const cli = resolveNapiCli({ searchPaths: [packageDir, repoRoot] });
// An isolated directory prevents a previous addon or declaration from making
// an incomplete build look successful. Keep it on the target filesystem so
// replacing the loader's file never truncates an addon already in use.
const staging = mkdtempSync(join(packageDir, ".napi-"));
try {
  const { command, args } = napiInvocation({
    cli,
    manifestPath: manifest,
    outputDir: staging,
    dts: "binding.d.ts",
  });
  const result = spawnSync(command, args, {
    cwd: packageDir,
    stdio: "inherit",
    env: releaseEnv(),
  });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`napi build failed (${result.signal ?? result.status})`);
  }

  const declarations = join(staging, "binding.d.ts");
  if (!existsSync(declarations)) {
    throw new Error(`napi build completed without writing ${declarations}`);
  }
  // napi may include a target suffix, e.g. linux-x64-gnu or win32-x64-msvc.
  // An explicit foreign Rust target must retain its own napi name. It cannot
  // be loaded on the build host or replace that host's working addon.
  const target = process.env.CARGO_BUILD_TARGET;
  let foreign;
  if (target) {
    const { parseTriple } = await import("@napi-rs/cli");
    const requested = parseTriple(target);
    const localPlatform = `${requested.platform}-${requested.arch}` === platform;
    const host =
      localPlatform &&
      execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (\S+)/m)?.[1];
    if (
      !localPlatform ||
      (host && parseTriple(host).platformArchABI !== requested.platformArchABI)
    ) {
      foreign = requested.platformArchABI;
    }
  }
  const stem = `lisca_napi.${foreign ?? platform}`;
  const built = readdirSync(staging).filter(
    (name) =>
      name === `${stem}.node` ||
      (!foreign && name.startsWith(`${stem}-`) && name.endsWith(".node")),
  );
  if (built.length !== 1) {
    throw new Error(`Expected one ${stem} addon from napi build, found ${built.length}`);
  }
  const addon = join(staging, built[0]);
  const output = join(packageDir, `${stem}.node`);
  if (!foreign) {
    // A native link can appear successful but leave unresolved symbols.
    // Probe the staged file explicitly and release the DLL handle on Windows
    // before renaming it. The probe also checks macOS string-pool alignment.
    const probe = spawnSync(process.execPath, [join(here, "verify-artifact.mjs"), addon], {
      stdio: "inherit",
    });
    if (probe.error) throw probe.error;
    if (probe.status !== 0) {
      throw new Error(`native addon verification failed (${probe.signal ?? probe.status})`);
    }
  }
  renameSync(addon, output);
  renameSync(declarations, join(packageDir, "binding.d.ts"));
  console.log(`wrote ${output}`);
} finally {
  rmSync(staging, { recursive: true, force: true });
}

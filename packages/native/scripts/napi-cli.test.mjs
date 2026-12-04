import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import { napiInvocation, resolveNapiCli } from "./napi-cli.mjs";

// This only proves path resolution and the spawn plan, not a Windows build.
// The point is that an extensionless `node_modules/.bin/napi` shim is never
// executed: the package's declared JS entry runs under `process.execPath`.

function fixture() {
  const root = mkdtempSync(join(tmpdir(), "lisca-napi-cli-"));
  const cliDir = join(root, "node_modules", "@napi-rs", "cli");
  mkdirSync(join(cliDir, "dist"), { recursive: true });
  writeFileSync(
    join(cliDir, "package.json"),
    JSON.stringify({
      name: "@napi-rs/cli",
      type: "module",
      bin: { napi: "./dist/cli.js", "napi-raw": "./cli.mjs" },
    }),
  );
  writeFileSync(join(cliDir, "dist", "cli.js"), "export {};\n");
  const requireFrom = join(root, "package.json");
  writeFileSync(requireFrom, "{}");
  return { root, cliDir, requireFrom };
}

test("resolves the package JS entry instead of the .bin shim", () => {
  const { root, cliDir, requireFrom } = fixture();
  try {
    const cli = resolveNapiCli({ requireFrom, searchPaths: [root] });
    assert.equal(cli, realpathSync(join(cliDir, "dist", "cli.js")));

    const invocation = napiInvocation({
      cli,
      manifestPath: join(root, "Cargo.toml"),
      outputDir: root,
      dts: "binding.d.ts",
    });
    assert.equal(invocation.command, process.execPath);
    assert.equal(invocation.args[0], cli);
    assert.ok(!invocation.args.some((arg) => arg.includes(`${join(".bin", "napi")}`)));
    assert.deepEqual(invocation.args.slice(1), [
      "build",
      "--manifest-path",
      join(root, "Cargo.toml"),
      "--output-dir",
      root,
      "--platform",
      "--release",
      "--dts",
      "binding.d.ts",
      "--no-js",
    ]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("fails loudly when @napi-rs/cli is not installed", () => {
  const root = mkdtempSync(join(tmpdir(), "lisca-napi-cli-missing-"));
  try {
    const requireFrom = join(root, "package.json");
    writeFileSync(requireFrom, "{}");
    assert.throws(
      () => resolveNapiCli({ requireFrom, searchPaths: [root] }),
      /@napi-rs\/cli is not installed/,
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

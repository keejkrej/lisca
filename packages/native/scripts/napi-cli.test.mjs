import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import { assertStringTableAligned, readSymtab } from "./macho.mjs";
import { napiInvocation, releaseEnv, resolveNapiCli } from "./napi-cli.mjs";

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
      main: "./index.js",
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

test("a rebuild publishes only the current native binary and declarations", (t) => {
  const { root, cliDir } = fixture();
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const pkg = join(root, "packages", "native");
  const scripts = join(pkg, "scripts");
  const crate = join(root, "crates", "lisca-napi");
  mkdirSync(scripts, { recursive: true });
  mkdirSync(crate, { recursive: true });
  writeFileSync(join(crate, "Cargo.toml"), "");
  for (const name of ["build.mjs", "napi-cli.mjs", "verify-artifact.mjs", "artifact.mjs"]) {
    copyFileSync(new URL(name, import.meta.url), join(scripts, name));
  }
  // Only the success marker substitutes for a valid host binary. A broken
  // addon goes through Node's real loader and must leave the working pair alone.
  writeFileSync(join(scripts, "macho.mjs"), "export function assertStringTableAligned() {}");
  writeFileSync(
    join(pkg, "resolve-library.cjs"),
    `
      exports.resolveLibraryPath = () => { throw Error("expected an explicit staging path"); };
      exports.loadNativeModule = (path) => {
        if (require("node:fs").readFileSync(path, "utf8") === "new") return {interfaceVersion: () => 2};
        return require(path);
      };
    `,
  );
  writeFileSync(
    join(cliDir, "index.js"),
    `export { parseTriple } from ${JSON.stringify(import.meta.resolve("@napi-rs/cli"))};`,
  );
  writeFileSync(
    join(cliDir, "dist", "cli.js"),
    `
      import { writeFileSync } from "node:fs";
      import { join } from "node:path";
      const dir = process.argv[process.argv.indexOf("--output-dir") + 1];
      const platform = process.platform + "-" + process.arch;
      const mode = process.env.TEST_BUILD;
      const target = process.env.TEST_FOREIGN || platform + "-gnu";
      if (mode !== "no-addon") {
        writeFileSync(join(dir, "lisca_napi." + target + ".node"), mode);
      }
      if (mode !== "no-dts") writeFileSync(join(dir, "binding.d.ts"), mode);
    `,
  );
  const run = (mode, env = {}) =>
    spawnSync(process.execPath, [join(scripts, "build.mjs")], {
      cwd: pkg,
      env: { ...process.env, CARGO_BUILD_TARGET: "", TEST_BUILD: mode, ...env },
      encoding: "utf8",
    });
  const addon = join(pkg, `lisca_napi.${process.platform}-${process.arch}.node`);
  const declarations = join(pkg, "binding.d.ts");
  writeFileSync(addon, "old");
  writeFileSync(declarations, "old");
  const first = run("new");
  assert.equal(first.status, 0, first.stderr);
  assert.equal(readFileSync(addon, "utf8"), "new");
  assert.equal(readFileSync(declarations, "utf8"), "new");

  for (const incomplete of ["no-addon", "no-dts", "unloadable"]) {
    const result = run(incomplete);
    assert.notEqual(result.status, 0, incomplete);
    if (incomplete === "unloadable") assert.match(result.stderr, /ERR_DLOPEN_FAILED/);
    assert.equal(readFileSync(addon, "utf8"), "new");
    assert.equal(readFileSync(declarations, "utf8"), "new");
  }

  // A foreign target keeps its ABI-specific name without passing through
  // the host loader. The old host addon remains usable.
  const [target, name] =
    process.platform === "win32"
      ? ["aarch64-unknown-linux-gnu", "linux-arm64-gnu"]
      : ["x86_64-pc-windows-msvc", "win32-x64-msvc"];
  const cross = run("foreign", { CARGO_BUILD_TARGET: target, TEST_FOREIGN: name });
  assert.equal(cross.status, 0, cross.stderr);
  assert.equal(readFileSync(join(pkg, `lisca_napi.${name}.node`), "utf8"), "foreign");
  assert.equal(readFileSync(addon, "utf8"), "new");
});

test("macOS release builds skip rustc's in-place strip", () => {
  const env = { PATH: "/usr/bin", CARGO_PROFILE_RELEASE_STRIP: "symbols" };
  assert.deepEqual(releaseEnv({ platform: "darwin", env }), {
    PATH: "/usr/bin",
    CARGO_PROFILE_RELEASE_STRIP: "none",
  });
  // Other platforms keep whatever the caller set.
  assert.equal(releaseEnv({ platform: "linux", env }), env);
  assert.equal(releaseEnv({ platform: "win32", env }), env);
});

// Synthetic 64-bit little-endian Mach-O with one LC_SYMTAB, enough to exercise
// the field dyld validates. The real failure had stroff=0x1fa02fc (4 mod 8).
function machoSymtabBuffer(stroff) {
  const buffer = Buffer.alloc(32 + 24);
  buffer.writeUInt32LE(0xfeedfacf, 0); // MH_MAGIC_64
  buffer.writeUInt32LE(1, 16); // ncmds
  buffer.writeUInt32LE(0x2, 32); // LC_SYMTAB
  buffer.writeUInt32LE(24, 36); // cmdsize
  buffer.writeUInt32LE(0x1000, 40); // symoff
  buffer.writeUInt32LE(4, 44); // nsyms
  buffer.writeUInt32LE(stroff, 48); // stroff
  buffer.writeUInt32LE(64, 52); // strsize
  return buffer;
}

test("reads LC_SYMTAB from a Mach-O image", () => {
  assert.deepEqual(readSymtab(machoSymtabBuffer(0x1008)), {
    symoff: 0x1000,
    nsyms: 4,
    stroff: 0x1008,
    strsize: 64,
  });
});

test("rejects a Mach-O string pool that is not 8-byte aligned", () => {
  const root = mkdtempSync(join(tmpdir(), "lisca-napi-macho-"));
  try {
    const misaligned = join(root, "misaligned.node");
    writeFileSync(misaligned, machoSymtabBuffer(0x1fa02fc));
    assert.throws(
      () => assertStringTableAligned(misaligned),
      /LC_SYMTAB string pool is not 8-byte aligned \(stroff=0x01fa02fc\)/,
    );

    const aligned = join(root, "aligned.node");
    writeFileSync(aligned, machoSymtabBuffer(0x1fa0300));
    assert.equal(assertStringTableAligned(aligned).stroff, 0x1fa0300);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("rejects a non-Mach-O file instead of assuming it is aligned", () => {
  assert.throws(() => readSymtab(Buffer.from("not a mach-o image")), /too small/);
  const wrongMagic = Buffer.alloc(64);
  wrongMagic.writeUInt32LE(0x12345678, 0);
  assert.throws(() => readSymtab(wrongMagic), /not a 64-bit little-endian Mach-O/);
});

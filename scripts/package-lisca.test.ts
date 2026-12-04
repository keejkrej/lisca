import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vite-plus/test";

import { readProduct } from "./lisca-product.ts";
import { nsisScript, parseArgs } from "./package-lisca.ts";

const root = resolve(import.meta.dirname, "..");
const script = resolve(root, "scripts/package-lisca.ts");

function dryRun(args: string[], env: NodeJS.ProcessEnv = process.env): Record<string, unknown> {
  const result = spawnSync(
    process.execPath,
    ["--experimental-strip-types", script, "--dry-run", ...args],
    {
      cwd: root,
      env,
      encoding: "utf8",
    },
  );
  expect(result.status, result.stderr).toBe(0);
  return JSON.parse(result.stdout) as Record<string, unknown>;
}

describe("package-lisca arguments", () => {
  it("defaults to the host and reads --dry-run", () => {
    expect(parseArgs(["--dry-run"], "macos")).toEqual({ target: "macos", dryRun: true });
    expect(parseArgs([], "linux")).toEqual({ target: "linux", dryRun: false });
    expect(parseArgs(["--target", "windows"], "windows")).toEqual({
      target: "windows",
      dryRun: false,
    });
  });

  it("rejects unknown arguments", () => {
    expect(() => parseArgs(["--publish"], "macos")).toThrow(/Unknown argument/);
    expect(() => parseArgs(["--target", "beos"], "macos")).toThrow(/Unknown target/);
  });
});

describe("package-lisca dry run", () => {
  it("prints valid artifact paths without credentials or a build", () => {
    const plan = dryRun([], { ...process.env, TAURI_SIGNING_PRIVATE_KEY: "" });
    expect(plan.product).toBe("LiSCA");
    expect(plan.target).toBe("macos");
    expect(plan.releaseArtifacts).toBe(false);
    const artifacts = plan.artifacts as Record<string, string | null>;
    expect(artifacts.installer).toMatch(/^apps\/desktop\/release\/dmg\/LiSCA_.*\.dmg$/);
    expect(artifacts.bundle).toBe("apps/desktop/release/macos/LiSCA.app");
    expect((plan.signing as Record<string, string>).updaterKey).toBe("absent");
  });

  it("describes the release runner names even from another host", () => {
    const linux = dryRun(["--target", "linux"]);
    expect((linux.artifacts as Record<string, string>).installer).toBe(
      "apps/desktop/release/appimage/LiSCA_0.6.1_amd64.AppImage",
    );
    expect(linux.updaterTarget).toBe("linux-x86_64");

    const windows = dryRun(["--target", "windows"]);
    expect((windows.artifacts as Record<string, string>).installer).toBe(
      "apps/desktop/release/nsis/LiSCA_0.6.1_x64-setup.exe",
    );

    const macos = dryRun([]);
    expect((macos.artifacts as Record<string, string>).installer).toBe(
      "apps/desktop/release/dmg/LiSCA_0.6.1_aarch64.dmg",
    );
  });

  it("lists the signed updater payload only for a release build", () => {
    const debug = dryRun([]);
    expect((debug.artifacts as Record<string, string | null>).updater).toBeNull();

    const release = dryRun([], {
      ...process.env,
      LISCA_UPDATER_ARTIFACTS: "1",
      TAURI_SIGNING_PRIVATE_KEY: "",
    });
    expect(release.releaseArtifacts).toBe(true);
    expect((release.artifacts as Record<string, string>).updater).toBe(
      "apps/desktop/release/macos/LiSCA_aarch64.app.tar.gz",
    );
    expect((release.signing as Record<string, string>).updaterKey).toBe("absent");
  });
});

describe("Windows NSIS script", () => {
  it("creates the per-user installer the updater launches", () => {
    const product = readProduct(root);
    const nsi = nsisScript(product, resolve(root, "apps/desktop/release/nsis/lisca-rune.exe"));
    expect(nsi).toContain('OutFile "apps\\desktop\\release\\nsis\\LiSCA_');
    expect(nsi).toContain("-setup.exe");
    expect(nsi).toContain("RequestExecutionLevel user");
    expect(nsi).toContain("WriteUninstaller");
    expect(nsi).toContain('CreateShortCut "$SMPROGRAMS');
    expect(nsi).not.toContain("RequestExecutionLevel admin");
  });
});

describe("Docker native addon packaging", () => {
  it("copies the cache-mounted build output into an ordinary stage path", () => {
    const dockerfile = readFileSync(resolve(root, "docker/Dockerfile"), "utf8");
    const stages = dockerfile.split(/^FROM /m);
    const native = stages.find((stage) => stage.startsWith("rust:"));
    if (!native) throw new Error("Dockerfile has no rust:native build stage");
    // The cargo target directory is a cache mount, so the addon must leave it
    // in the same RUN before the stage ends.
    expect(native).toContain("--mount=type=cache,target=/app/target");
    expect(native).toContain("cp /app/target/release/liblisca_napi.so /out/lisca_napi.so");
    expect(native).toContain("test -s /out/lisca_napi.so");

    // A later stage must COPY the ordinary output, never the cached target.
    expect(dockerfile).toContain(
      "COPY --from=native-build /out/lisca_napi.so /app/packages/native/lisca_napi.node",
    );
    expect(dockerfile).not.toMatch(/COPY --from=native-build \/app\/target/);
  });
});

describe("desktop workflows", () => {
  it("build the Rune packager instead of tauri build", () => {
    const workflow = readFileSync(resolve(root, ".github/workflows/desktop-package.yml"), "utf8");
    expect(workflow).toContain("pnpm run dist");
    expect(workflow).not.toContain("tauri build");
    expect(workflow).toContain("apps/desktop/release/macos/LiSCA.app");
  });

  it("signs updater payloads with the native crate, not the removed CLI", () => {
    const script = readFileSync(resolve(root, "scripts/package-lisca.ts"), "utf8");
    expect(script).toContain('"lisca-sign"');
    expect(script).toContain('"--version"');
    expect(script).toContain("signUpdaterArtifact(archive, config.version)");
    expect(script).toContain("signUpdaterArtifact(installer, config.version)");
    expect(script).toContain("signUpdaterArtifact(appImage, config.version)");
    expect(script).not.toContain("@tauri-apps/cli");
  });

  it("keeps the platform matrix and updater asset names stable", () => {
    const release = readFileSync(resolve(root, ".github/workflows/release.yml"), "utf8");
    expect(release).toContain('"macos-latest","windows-latest","ubuntu-latest"');
    const workflow = readFileSync(resolve(root, ".github/workflows/desktop-package.yml"), "utf8");
    expect(workflow).toContain("*.app.tar.gz");
    expect(workflow).toContain("nsis/*-setup.exe.sig");
    expect(workflow).toContain("appimage/*.AppImage.sig");
  });
});

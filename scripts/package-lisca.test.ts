import { spawnSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vite-plus/test";

import { artifactNames, readProduct, releaseLayout } from "./lisca-product.ts";
import { nsisScript, parseArgs, stampWindowsExecutable } from "./package-lisca.ts";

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
  const product = readProduct(root);
  const macArch = process.platform === "darwin" && process.arch === "x64" ? "x86_64" : "aarch64";

  it.each([
    ["x64", "amd64", "linux-x86_64"],
    ["arm64", "aarch64", "linux-aarch64"],
  ])("plans Linux %s installer and updater names", (arch, label, updater) => {
    expect(releaseLayout(product, "linux", arch).installer).toBe(
      `apps/desktop/release/appimage/LiSCA_${product.version}_${label}.AppImage`,
    );
    expect(artifactNames(product, "linux", arch).updaterTarget).toBe(updater);
  });

  it("prints valid artifact paths without credentials or a build", () => {
    const plan = dryRun(["--target", "macos"], {
      ...process.env,
      TAURI_SIGNING_PRIVATE_KEY: "",
    });
    expect(plan.product).toBe("LiSCA");
    expect(plan.target).toBe("macos");
    expect(plan.releaseArtifacts).toBe(false);
    const artifacts = plan.artifacts as Record<string, string | null>;
    expect(artifacts.installer).toMatch(/^apps\/desktop\/release\/dmg\/LiSCA_.*\.dmg$/);
    expect(artifacts.bundle).toBe("apps/desktop/release/macos/LiSCA.app");
    expect((plan.signing as Record<string, string>).updaterKey).toBe("absent");
  });

  it("uses the local architecture on the host OS and the release runner on other targets", () => {
    const linux = dryRun(["--target", "linux"]);
    const linuxArm = process.platform === "linux" && process.arch === "arm64";
    expect((linux.artifacts as Record<string, string>).installer).toBe(
      `apps/desktop/release/appimage/LiSCA_${product.version}_${linuxArm ? "aarch64" : "amd64"}.AppImage`,
    );
    expect(linux.updaterTarget).toBe(linuxArm ? "linux-aarch64" : "linux-x86_64");

    const windows = dryRun(["--target", "windows"]);
    expect((windows.artifacts as Record<string, string>).installer).toBe(
      `apps/desktop/release/nsis/LiSCA_${product.version}_x64-setup.exe`,
    );

    const macos = dryRun(["--target", "macos"]);
    expect((macos.artifacts as Record<string, string>).installer).toBe(
      `apps/desktop/release/dmg/LiSCA_${product.version}_${macArch}.dmg`,
    );
  });

  it("lists the signed updater payload only for a release build", () => {
    const debug = dryRun(["--target", "macos"]);
    expect((debug.artifacts as Record<string, string | null>).updater).toBeNull();

    const release = dryRun(["--target", "macos"], {
      ...process.env,
      LISCA_UPDATER_ARTIFACTS: "1",
      TAURI_SIGNING_PRIVATE_KEY: "",
    });
    expect(release.releaseArtifacts).toBe(true);
    expect((release.artifacts as Record<string, string>).updater).toBe(
      `apps/desktop/release/macos/LiSCA_${macArch}.app.tar.gz`,
    );
    expect((release.signing as Record<string, string>).updaterKey).toBe("absent");
  });
});

describe("Windows NSIS script", () => {
  it("installs and removes the desktop font and icon licenses", () => {
    const nsi = nsisScript(readProduct(root), resolve(root, "lisca-rune.exe"));
    for (const name of ["Outfit-OFL.txt", "Phosphor-LICENSE.txt"]) {
      const source = resolve(root, "apps/desktop/rune/assets", name).replaceAll("/", "\\");
      expect(nsi).toContain(`File "${source}"`);
      expect(nsi).toContain(`Delete "$INSTDIR\\${name}"`);
    }
  });

  it("creates the per-user installer the updater launches", () => {
    const product = readProduct(root);
    const stage = resolve(root, "apps/desktop/release/nsis");
    const nsi = nsisScript(product, resolve(stage, "lisca-rune.exe"));
    const installer = resolve(stage, `LiSCA_${product.version}_x64-setup.exe`).replaceAll(
      "/",
      "\\",
    );
    expect(nsi).toContain(`OutFile "${installer}"`);
    expect(nsi).toContain("RequestExecutionLevel user");
    expect(nsi).toContain("WriteUninstaller");
    expect(nsi).toContain('CreateShortCut "$SMPROGRAMS');
    expect(nsi).toContain('"DisplayIcon" "$INSTDIR\\${APP_EXE}"');
    expect(nsi).not.toContain("RequestExecutionLevel admin");
  });

  it.skipIf(process.platform !== "win32")(
    "embeds the product icon in the Windows executable",
    async () => {
      const stage = mkdtempSync(join(tmpdir(), "lisca-windows-icon-"));
      const exe = join(stage, "lisca-rune.exe");
      try {
        copyFileSync(process.execPath, exe);
        await stampWindowsExecutable(readProduct(root), exe);

        const icon = readFileSync(resolve(root, "assets/brand/icon.ico"));
        const binary = readFileSync(exe);
        const frames = icon.readUInt16LE(4);
        expect(frames).toBeGreaterThan(0);
        for (let frame = 0; frame < frames; frame += 1) {
          const entry = 6 + frame * 16;
          const length = icon.readUInt32LE(entry + 8);
          const offset = icon.readUInt32LE(entry + 12);
          expect(binary.includes(icon.subarray(offset, offset + length))).toBe(true);
        }
      } finally {
        rmSync(exe, { force: true });
        rmdirSync(stage);
      }
    },
  );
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

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vite-plus/test";

import {
  appBuildNumber,
  artifactNames,
  linuxDesktopEntry,
  macInfoPlist,
  readProduct,
  releaseLayout,
  RELEASE_TARGETS,
  updaterTarget,
  validateProduct,
} from "./lisca-product.ts";
import { buildUpdaterManifest, updaterPlatform } from "./updater-manifest.ts";

const root = resolve(import.meta.dirname, "..");
const product = readProduct(root);

describe("canonical product config", () => {
  it("keeps the identifier, name and version the shipping app uses", () => {
    expect(product.identifier).toBe("com.lisca.app");
    expect(product.productName).toBe("LiSCA");
    expect(product.version).toMatch(/^\d+\.\d+\.\d+/);
    const desktopPackage = JSON.parse(
      readFileSync(resolve(root, "apps/desktop/package.json"), "utf8"),
    ) as { version: string };
    expect(desktopPackage.version).toBe(product.version);
  });

  it("does not rotate the feed URL or the updater public key", () => {
    const rustConfig = readFileSync(resolve(root, "crates/lisca-updater/src/config.rs"), "utf8");
    expect(rustConfig).toContain(product.updater.publicKey);
    expect(rustConfig).toContain(product.updater.endpoint);
    expect(rustConfig).toContain(product.updater.legacyEndpoint);
    expect(product.updater.endpoint).toContain("/releases/download/lisca-update/latest.json");
    expect(product.updater.legacyEndpoint).toContain(
      "/releases/download/studio-update/latest.json",
    );
    expect(product.updater.requireSignedVersion).toBe(true);
  });

  it("rejects an identifier or version that would ship another app", () => {
    expect(() => validateProduct(root, { ...product, identifier: "com.example.other" })).toThrow(
      /com\.lisca\.app/,
    );
    expect(() => validateProduct(root, { ...product, version: "nope" })).toThrow(/SemVer/);
    expect(() => validateProduct(root, { ...product, version: "0.6.2" })).toThrow(/package\.json/);
  });

  it("requires signed release versions in the shipped updater config", () => {
    expect(() =>
      validateProduct(root, {
        ...product,
        updater: { ...product.updater, requireSignedVersion: false },
      }),
    ).toThrow(/requireSignedVersion/);
  });
});

describe("release artifact names", () => {
  it("uses the names the existing updater manifest already recognizes", () => {
    for (const target of RELEASE_TARGETS) {
      const os = target.startsWith("darwin")
        ? "macos"
        : target.startsWith("windows")
          ? "windows"
          : "linux";
      const arch = target.endsWith("aarch64") ? "arm64" : "x64";
      const names = artifactNames(product, os, arch);
      expect(names.updaterTarget).toBe(target);
      expect(updaterPlatform(names.updater ?? names.installer)).toBe(target);
    }
  });

  it("publishes the same top-level layout the workflow reads", () => {
    const mac = artifactNames(product, "macos", "arm64");
    expect(mac).toEqual({
      installer: `LiSCA_${product.version}_aarch64.dmg`,
      updater: "LiSCA_aarch64.app.tar.gz",
      updaterTarget: "darwin-aarch64",
    });
    expect(releaseLayout(product, "macos", "arm64").bundle).toBe(
      "apps/desktop/release/macos/LiSCA.app",
    );
    expect(artifactNames(product, "windows", "x64")).toEqual({
      installer: `LiSCA_${product.version}_x64-setup.exe`,
      updater: `LiSCA_${product.version}_x64-setup.exe`,
      updaterTarget: "windows-x86_64",
    });
    expect(artifactNames(product, "linux", "x64")).toEqual({
      installer: `LiSCA_${product.version}_amd64.AppImage`,
      updater: `LiSCA_${product.version}_amd64.AppImage`,
      updaterTarget: "linux-x86_64",
    });
  });

  it("produces a complete manifest with the existing publisher", () => {
    const mac = artifactNames(product, "macos", "arm64");
    const windows = artifactNames(product, "windows", "x64");
    const linux = artifactNames(product, "linux", "x64");
    const manifest = buildUpdaterManifest({
      version: product.version,
      notes: `LiSCA ${product.version}`,
      pubDate: "2026-12-04T00:00:00Z",
      tag: `lisca-v${product.version}`,
      owner: "keejkrej",
      repo: "lisca",
      files: [
        { name: mac.updater!, signature: "bWFj" },
        { name: windows.updater!, signature: "d2lu" },
        { name: linux.updater!, signature: "bGludXg=" },
      ],
    });
    expect(Object.keys(manifest.platforms).toSorted()).toEqual([
      "darwin-aarch64",
      "linux-x86_64",
      "windows-x86_64",
    ]);
    expect(manifest.platforms["darwin-aarch64"]?.url).toContain(mac.updater!);
    expect(manifest.platforms["linux-x86_64"]?.url).toContain(linux.updater!);
  });

  it("maps host architectures to feed keys", () => {
    expect(updaterTarget("macos", "arm64")).toBe("darwin-aarch64");
    expect(updaterTarget("macos", "x64")).toBe("darwin-x86_64");
    expect(updaterTarget("windows", "x64")).toBe("windows-x86_64");
    expect(updaterTarget("linux", "x64")).toBe("linux-x86_64");
    expect(updaterTarget("linux", "arm64")).toBe("linux-aarch64");
  });
});

describe("bundle metadata", () => {
  it("writes the macOS identity, icon and run metadata", () => {
    const plist = macInfoPlist(product);
    expect(plist).toContain("<key>CFBundleIdentifier</key><string>com.lisca.app</string>");
    expect(plist).toContain("<key>CFBundleName</key><string>LiSCA</string>");
    expect(plist).toContain("<key>CFBundleExecutable</key><string>lisca-rune</string>");
    expect(plist).toContain(
      `<key>CFBundleShortVersionString</key><string>${product.version}</string>`,
    );
    expect(plist).toContain("<key>CFBundleIconFile</key><string>icon</string>");
    expect(plist).toContain("<key>NSHighResolutionCapable</key><true/>");
    expect(appBuildNumber("0.6.1")).toBe("601");
    expect(appBuildNumber("1.20.3")).toBe("12003");
  });

  it("writes a Linux desktop entry that runs the Rune binary", () => {
    const entry = linuxDesktopEntry(product);
    expect(entry).toContain(`Exec=${product.linux.binaryName} %U`);
    expect(entry).toContain("Name=LiSCA");
    expect(entry).toContain("Type=Application");
  });
});

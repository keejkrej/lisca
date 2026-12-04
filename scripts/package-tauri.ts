#!/usr/bin/env node
/**
 * Build the web frontend and the Tauri app with its embedded Rust backend.
 *
 * Usage:
 *   pnpm dist
 *   node --experimental-strip-types scripts/package-tauri.ts
 *
 * LiSCA is the only desktop product, so no product argument is needed.
 */
import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { DESKTOP_PRODUCTS } from "./lisca-desktop-products.cjs";
import { runVpSync } from "./node-run.ts";
import { tauriUpdaterBuildConfig } from "./updater-manifest.ts";

const root = resolve(import.meta.dirname, "..");

function stageArtifacts(desktopDir: string): void {
  const resourcesDir = join(desktopDir, "src-tauri", "resources");

  rmSync(resourcesDir, { recursive: true, force: true });
  mkdirSync(resourcesDir, { recursive: true });

  const brandSrc = join(root, "assets", "brand");
  if (!existsSync(brandSrc)) {
    console.error(`Missing brand assets at ${brandSrc}`);
    process.exit(1);
  }
  cpSync(brandSrc, join(resourcesDir, "brand"), { recursive: true });

  // ONNX weights stay off the installer. Smart tools are deferred to a hosted
  // service, and killing predict resolves a local cache or LISCA_KILL_MODEL.
}

const cfg = DESKTOP_PRODUCTS.lisca;
const desktopDir = resolve(root, cfg.desktopDir);

console.log(`Building ${cfg.productName} for ${process.platform}...`);

runVpSync(["run", "--filter", cfg.webPkg, "build"], {
  cwd: root,
  env: { ...process.env, VITE_DESKTOP: "1" },
});

stageArtifacts(desktopDir);

const releaseUpdater = process.env.LISCA_UPDATER_ARTIFACTS === "1";
runVpSync(
  ["exec", "tauri", "build", "--config", JSON.stringify(tauriUpdaterBuildConfig(releaseUpdater))],
  {
    cwd: desktopDir,
    env: process.env,
  },
);

const bundleSrc = join(root, "target", "release", "bundle");
const bundleDest = join(desktopDir, "release");
rmSync(bundleDest, { recursive: true, force: true });
if (existsSync(bundleSrc)) {
  cpSync(bundleSrc, bundleDest, { recursive: true });
}

console.log(`\nInstallers written to ${bundleDest}`);

#!/usr/bin/env node
/**
 * Build the LiSCA web frontend for a Tauri desktop bundle.
 *
 * Usage:
 *   node --experimental-strip-types scripts/build-tauri-frontend.ts
 */
import { resolve } from "node:path";
import { DESKTOP_PRODUCTS } from "./lisca-desktop-products.cjs";
import { runVpSync } from "./node-run.ts";

const root = resolve(import.meta.dirname, "..");

runVpSync(["run", "--filter", DESKTOP_PRODUCTS.lisca.webPkg, "build"], {
  cwd: root,
  env: { ...process.env, VITE_DESKTOP: "1" },
});

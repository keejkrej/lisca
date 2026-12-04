#!/usr/bin/env node
/**
 * Create the ignored Tauri resource staging directory before `cargo check`.
 *
 * Tauri validates `bundle.resources` while compiling the desktop crate, even
 * though brand assets are only staged by `package-tauri.ts` for a release build.
 * Keeping the directory ignored avoids committing empty packaging state; desktop
 * typecheck creates one empty, ignored directory before Cargo runs. Release
 * packaging still replaces it with the real resources.
 */
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { DESKTOP_PRODUCTS } from "./lisca-desktop-products.cjs";

const root = resolve(import.meta.dirname, "..");
mkdirSync(resolve(root, DESKTOP_PRODUCTS.lisca.desktopDir, "src-tauri", "resources"), {
  recursive: true,
});

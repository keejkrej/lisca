#!/usr/bin/env bun
/**
 * Build the fullstack browser client and product theme with `Bun.build`.
 *
 *   pnpm build
 *
 * The host builds and caches the same bundle at startup (`buildClientBundle`);
 * this command writes the browser assets to `apps/server/dist` for inspection
 * and Docker build validation.
 */
import { mkdir, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

import { buildClientBundle } from "../apps/server/src/fullstack/client-build.ts";

const root = resolve(import.meta.dirname, "..");

export async function buildFullstackClient(repoRoot = root): Promise<string> {
  const { script, stylesheet, icon } = await buildClientBundle();
  const directory = resolve(repoRoot, "apps", "server", "dist");
  const output = resolve(directory, "client.js");
  await mkdir(directory, { recursive: true });
  await Promise.all([
    writeFile(output, script, "utf8"),
    writeFile(resolve(directory, "client.css"), stylesheet, "utf8"),
    writeFile(resolve(directory, "favicon.ico"), icon),
  ]);
  return output;
}

const invoked =
  process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (invoked) {
  const output = await buildFullstackClient();
  console.log(`[build] wrote ${output} with client.css and favicon.ico`);
}

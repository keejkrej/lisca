#!/usr/bin/env bun
/**
 * Build the fullstack browser client with `Bun.build`.
 *
 *   pnpm build
 *
 * The host builds and caches the same bundle at startup (`buildClientBundle`);
 * this command writes the production artifact to `apps/server/dist/client.js`
 * for inspection and Docker build validation. It does not build the removed
 * `@lisca/web` SPA, and there is no Vite build in this path.
 */
import { mkdir, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

import { buildClientBundle } from "../apps/server/src/fullstack/client-build.ts";

const root = resolve(import.meta.dirname, "..");

export async function buildFullstackClient(repoRoot = root): Promise<string> {
  const script = await buildClientBundle();
  const output = resolve(repoRoot, "apps", "server", "dist", "client.js");
  await mkdir(resolve(repoRoot, "apps", "server", "dist"), { recursive: true });
  await writeFile(output, script, "utf8");
  return output;
}

const invoked =
  process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (invoked) {
  const output = await buildFullstackClient();
  console.log(`[build] wrote ${output}`);
}

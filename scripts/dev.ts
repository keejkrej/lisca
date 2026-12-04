#!/usr/bin/env bun
/**
 * Run the LiSCA Bun + Effect fullstack host for development.
 *
 *   pnpm dev
 *   pnpm dev -- --workspace /path/to/workspace
 *   pnpm dev -- --no-build
 *
 * The host binds loopback only (the same code enforces that), serves its own
 * browser transport and the client bundle built by `Bun.build`, and reads real
 * workspaces through the `@lisca/native` addon. There is no Vite server, Axum
 * backend, API proxy, or SPA dist directory in this path.
 */
import { type ChildProcess } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

import { runSync, spawnInherit } from "./node-run.ts";

export const FULLSTACK_PORTS = {
  lisca: 18767,
  mock: 18777,
} as const;

export interface DevOptions {
  port: number;
  workspace?: string;
  open: boolean;
  build: boolean;
}

const root = resolve(import.meta.dirname, "..");

export function nativeArtifactPath(
  repoRoot: string,
  platform: string = process.platform,
  arch: string = process.arch,
): string {
  return resolve(repoRoot, "packages", "native", `lisca_napi.${platform}-${arch}.node`);
}

export function needsNativeBuild(
  repoRoot: string,
  exists: (path: string) => boolean = existsSync,
  platform: string = process.platform,
  arch: string = process.arch,
): boolean {
  return !exists(nativeArtifactPath(repoRoot, platform, arch));
}

export function fullstackUrl(port: number, workspace?: string): string {
  const base = `http://127.0.0.1:${port}/assay`;
  return workspace === undefined ? base : `${base}?workspace=${encodeURIComponent(workspace)}`;
}

export function parseDevArgs(argv: string[]): DevOptions {
  let port = FULLSTACK_PORTS.lisca;
  let workspace: string | undefined;
  let open = false;
  let build = true;

  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index] ?? "";
    if (argument === "--") continue;
    if (argument === "--open") {
      open = true;
      continue;
    }
    if (argument === "--no-build") {
      build = false;
      continue;
    }
    const equals = argument.indexOf("=");
    const name = equals === -1 ? argument : argument.slice(0, equals);
    const inline = equals === -1 ? undefined : argument.slice(equals + 1);
    const take = (): string => {
      if (inline !== undefined) return inline;
      const next = argv[index + 1];
      if (!next || next.startsWith("-")) throw new Error(`Missing value for ${name}`);
      index += 1;
      return next;
    };
    if (name === "--port") {
      port = Number(take());
      if (!Number.isInteger(port) || port < 1 || port > 65535) {
        throw new Error("--port must be an integer between 1 and 65535.");
      }
      continue;
    }
    if (name === "--workspace") {
      workspace = resolve(take());
      continue;
    }
    throw new Error(`Unknown argument '${argument}'.`);
  }

  return { port, workspace, open, build };
}

export function startFullstack(options: {
  port: number;
  workspace?: string;
  root?: string;
}): ChildProcess {
  const repoRoot = options.root ?? root;
  return spawnInherit("bun", [resolve(repoRoot, "apps/server/src/fullstack/main.ts")], {
    cwd: repoRoot,
    env: {
      ...process.env,
      LISCA_FULLSTACK_PORT: String(options.port),
      ...(options.workspace === undefined ? {} : { LISCA_WORKSPACE: options.workspace }),
    },
  });
}

export function ensureNativeAddon(repoRoot = root): void {
  if (!needsNativeBuild(repoRoot)) return;
  console.log("[dev] no native addon yet; building @lisca/native…");
  runSync(process.platform === "win32" ? "pnpm.cmd" : "pnpm", ["native:build"], {
    cwd: repoRoot,
  });
}

async function waitForUrl(url: string, timeoutMs = 30_000): Promise<boolean> {
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    try {
      await fetch(url, { redirect: "manual" });
      return true;
    } catch {
      await new Promise((resolvePromise) => setTimeout(resolvePromise, 150));
    }
  }
  return false;
}

function openUrl(url: string): void {
  const command =
    process.platform === "darwin" ? "open" : process.platform === "win32" ? "cmd" : "xdg-open";
  const args = process.platform === "win32" ? ["/c", "start", "", url] : [url];
  try {
    spawnInherit(command, args).unref();
  } catch {
    // A headless machine still prints the URL; opening a browser is optional.
  }
}

export async function runDev(argv: string[], repoRoot = root): Promise<number> {
  let options: DevOptions;
  try {
    options = parseDevArgs(argv);
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    return 1;
  }

  if (options.build) ensureNativeAddon(repoRoot);

  const url = fullstackUrl(options.port, options.workspace);
  console.log(`[dev] LiSCA fullstack on ${url}`);
  console.log("[dev] loopback only; use the Docker image for LAN access.");

  const child = startFullstack({ ...options, root: repoRoot });
  if (options.open) {
    void waitForUrl(url).then((ready) => {
      if (ready) openUrl(url);
      else console.warn(`[dev] ${url} did not answer before the open timeout.`);
    });
  }

  return await new Promise<number>((resolvePromise) => {
    const stop = (signal: NodeJS.Signals) => {
      if (child.exitCode === null && child.signalCode === null) child.kill(signal);
    };
    process.on("SIGINT", () => stop("SIGINT"));
    process.on("SIGTERM", () => stop("SIGTERM"));
    child.on("exit", (code, signal) => resolvePromise(code ?? (signal ? 0 : 1)));
  });
}

const invoked =
  process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (invoked) {
  const code = await runDev(process.argv.slice(2));
  if (code !== 0) process.exit(code);
}

#!/usr/bin/env bun
/**
 * Serve the Bun + Effect fullstack host on the loopback dev port.
 *
 *   pnpm serve
 *   pnpm serve -- --port=18767
 *
 * The host itself always binds 127.0.0.1. For LAN access, run the Docker image:
 * its nginx listener forwards to this loopback host inside the container.
 */
import { type ChildProcess } from "node:child_process";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

import { spawnInherit } from "./node-run.ts";

const DEFAULT_PORT = 18767;

export function parseServeArgs(argv: string[]): { port: number } {
  let port = DEFAULT_PORT;
  for (const argument of argv) {
    if (argument === "--") continue;
    if (argument.startsWith("--port=")) {
      port = Number(argument.slice("--port=".length));
    } else {
      throw new Error(`Unknown argument '${argument}'.`);
    }
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      throw new Error("--port must be an integer between 1 and 65535.");
    }
  }
  return { port };
}

export function startServe(
  argv: string[],
  repoRoot = resolve(import.meta.dirname, ".."),
): ChildProcess {
  const { port } = parseServeArgs(argv);
  return spawnInherit("bun", [resolve(repoRoot, "apps/server/src/fullstack/main.ts")], {
    cwd: repoRoot,
    env: { ...process.env, LISCA_FULLSTACK_PORT: String(port) },
  });
}

const invoked =
  process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (invoked) {
  let child: ChildProcess;
  try {
    child = startServe(process.argv.slice(2));
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
  child.on("exit", (code) => process.exit(code ?? 0));
  const stop = (signal: NodeJS.Signals) => {
    if (child.exitCode === null && child.signalCode === null) child.kill(signal);
  };
  process.on("SIGINT", () => stop("SIGINT"));
  process.on("SIGTERM", () => stop("SIGTERM"));
}

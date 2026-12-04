import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, openSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import type { CallToolResult } from "@modelcontextprotocol/sdk/types.js";
import {
  PRODUCTS,
  PRODUCT_TITLES,
  SERVER_BINARY,
  SERVER_PACKAGE,
  isLoopbackTarget,
  mcpStateDir,
  productBaseUrl,
  productPort,
  repoRoot,
  targetBinary,
} from "./config.ts";
import { probeProduct } from "./http.ts";
import { errorFrom, jsonResult, textResult, type LiscaTool } from "./tool.ts";

const STARTUP_TIMEOUT_MS = 30_000;
const DEFAULT_BUILD_TIMEOUT_MS = 15 * 60_000;

/** Pid of a server started by this process, so server_stop can stop it. */
let spawnedPid: number | undefined;

export function serverLiscaTools(): LiscaTool[] {
  return [
    {
      name: "server_status",
      title: "App server status",
      description:
        "Report whether the LiSCA app server is reachable right now. " +
        "The row shows its JSON API URL, a health probe, and whether the server binary is built. " +
        "The contract tools (align_*, annotate_*, app_*, tasks_*, fs_*) need the server running.",
      inputSchema: {
        type: "object",
        properties: {},
      },
      handler: async () => {
        try {
          const probe = await probeProduct();
          const url = productBaseUrl();
          const report = {
            product: PRODUCTS[0],
            title: PRODUCT_TITLES.lisca,
            url,
            remote: !isLoopbackTarget(url),
            running: probe.running,
            latencyMs: probe.latencyMs ?? null,
            binary: binaryReport(),
          };
          const hints: string[] = [];
          if (!report.running) {
            hints.push(
              "The app server is not running. Call server_start to boot it (local checkouts) or start the remote deployment.",
            );
          }
          if (report.remote) {
            hints.push(
              "Remote target: server_start and server_stop manage local binaries only — manage the remote deployment with its own tooling.",
            );
          }
          return jsonResult({
            servers: [report],
            running: report.running ? [report.product] : [],
            hint: hints.length > 0 ? hints.join(" ") : undefined,
          });
        } catch (cause) {
          return errorFrom(cause);
        }
      },
    },
    {
      name: "server_start",
      title: "Start the app server",
      description:
        "Start the LiSCA app server binary in the background, then wait until its JSON API answers. " +
        "Uses target/release first, then target/debug; set build=true to `cargo build` the binary first when " +
        "neither exists. Detached from this MCP server: it keeps running after the session. " +
        `Logs go to target/mcp/${SERVER_BINARY}.log. Only manages servers on this machine: when the ` +
        "base URL points at a remote deployment (LISCA_MCP_URL or LISCA_MCP_HOST), it refuses and leaves " +
        "that deployment to its own tooling.",
      inputSchema: {
        type: "object",
        properties: {
          build: {
            type: "boolean",
            description: `When no binary exists, build it first (cargo build --release -p ${SERVER_PACKAGE}). Default false.`,
          },
          buildTimeoutMs: {
            type: "integer",
            minimum: 30_000,
            description: `Budget for the optional build. Default ${DEFAULT_BUILD_TIMEOUT_MS}.`,
          },
        },
      },
      handler: async (args) => {
        try {
          const url = productBaseUrl();
          if (!isLoopbackTarget(url)) {
            return errorFrom(
              new Error(
                `LiSCA is configured at ${url}, which is not on this machine, so lisca-mcp cannot ` +
                  `start a binary for it here. Start the app in its remote deployment (container or host) with ` +
                  `your deployment tooling, or clear LISCA_MCP_URL / LISCA_MCP_HOST to manage local servers again.`,
              ),
            );
          }
          const probe = await probeProduct();
          if (probe.running) {
            return textResult(
              `${PRODUCT_TITLES.lisca} server is already running at ${productBaseUrl()} (latency ${probe.latencyMs} ms).`,
            );
          }
          const binary = resolveServerBinary();
          if (!binary && !args.build) {
            return errorFrom(
              new Error(
                `No ${SERVER_BINARY} binary found under target/release or target/debug. ` +
                  `Call server_start with build=true to build it first (cargo build --release -p ${SERVER_PACKAGE}).`,
              ),
            );
          }
          if (!binary) {
            const build = spawnSync("cargo", ["build", "--release", "-p", SERVER_PACKAGE], {
              cwd: repoRoot(),
              timeout: numberArg(args.buildTimeoutMs, DEFAULT_BUILD_TIMEOUT_MS),
              encoding: "utf8",
            });
            if (build.status !== 0) {
              return errorFrom(
                new Error(
                  `cargo build --release -p ${SERVER_PACKAGE} failed (exit ${build.status}):\n${tail(build.stderr ?? build.stdout ?? "", 2000)}`,
                ),
              );
            }
          }
          const chosen = resolveServerBinary();
          if (!chosen) {
            return errorFrom(
              new Error(`Build finished but no ${SERVER_BINARY} binary appeared under target/.`),
            );
          }
          return await launchServer(chosen);
        } catch (cause) {
          return errorFrom(cause);
        }
      },
    },
    {
      name: "server_stop",
      title: "Stop the app server",
      description:
        "Stop the LiSCA app server that was started by this MCP server (or by a previous session's pidfile). " +
        "Servers not started through lisca-mcp are left alone with a notice — stop those by hand, and remote " +
        "deployments with their own tooling.",
      inputSchema: {
        type: "object",
        properties: {},
      },
      handler: async () => {
        try {
          const url = productBaseUrl();
          if (!isLoopbackTarget(url)) {
            return errorFrom(
              new Error(
                `LiSCA is configured at ${url}, which is not on this machine; lisca-mcp ` +
                  `only stops servers it started locally. Stop the remote instance with its own deployment tooling.`,
              ),
            );
          }
          const pid = readSpawnedPid();
          if (pid === null) {
            const probe = await probeProduct();
            return textResult(
              probe.running
                ? `A ${PRODUCT_TITLES.lisca} server is running at ${productBaseUrl()}, but it was not started by lisca-mcp — stop it yourself.`
                : `No ${PRODUCT_TITLES.lisca} server is running.`,
            );
          }
          process.kill(pid, "SIGTERM");
          const gone = await waitUntil(async () => !(await probeProduct(300)).running, 10_000, 250);
          if (!gone) {
            try {
              process.kill(pid, "SIGKILL");
            } catch {
              // already dead
            }
          }
          spawnedPid = undefined;
          rmSync(pidFile(), { force: true });
          return textResult(`Stopped ${PRODUCT_TITLES.lisca} server (pid ${pid}).`);
        } catch (cause) {
          return errorFrom(cause);
        }
      },
    },
  ];
}

async function launchServer(binary: string): Promise<CallToolResult> {
  mkdirSync(mcpStateDir(), { recursive: true });
  const logPath = path.join(mcpStateDir(), `${SERVER_BINARY}.log`);
  const log = { fd: openSync(logPath, "w") };
  const child = spawn(binary, [], {
    cwd: repoRoot(),
    detached: true,
    stdio: ["ignore", log.fd, log.fd],
    env: {
      ...process.env,
      PORT: String(productPort()),
    },
  });
  child.unref();
  if (child.pid === undefined) {
    throw new Error("The LiSCA server exited before reporting a pid.");
  }
  spawnedPid = child.pid;
  writeFileSync(pidFile(), `${child.pid}\n`);
  const ready = await waitUntil(
    async () => (await probeProduct(1000)).running,
    STARTUP_TIMEOUT_MS,
    500,
  );
  const result: Record<string, unknown> = {
    product: PRODUCTS[0],
    title: PRODUCT_TITLES.lisca,
    pid: child.pid,
    url: productBaseUrl(),
    binary,
    logPath,
  };
  if (!ready) {
    result.warning =
      `Server did not answer /fs/home within ${STARTUP_TIMEOUT_MS / 1000}s. ` +
      `Check ${logPath}; it may still be starting.`;
  }
  return jsonResult(result);
}

function pidFile(): string {
  return path.join(mcpStateDir(), `${SERVER_BINARY}.pid`);
}

function readSpawnedPid(): number | null {
  if (spawnedPid !== undefined && processExists(spawnedPid)) {
    return spawnedPid;
  }
  try {
    const pid = Number.parseInt(readFileSync(pidFile(), "utf8").trim(), 10);
    if (Number.isInteger(pid) && processExists(pid)) {
      return pid;
    }
  } catch {
    // no pidfile
  }
  return null;
}

function processExists(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

async function waitUntil(
  condition: () => Promise<boolean>,
  timeoutMs: number,
  intervalMs: number,
): Promise<boolean> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await condition()) {
      return true;
    }
    await sleep(intervalMs);
  }
  return await condition();
}

export function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function numberArg(value: unknown, fallback: number): number {
  const parsed = Number(value);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

function resolveServerBinary(): string | null {
  for (const release of [true, false]) {
    const binary = targetBinary(SERVER_BINARY, release);
    if (existsSync(binary)) {
      return binary;
    }
  }
  return null;
}

function binaryReport() {
  return {
    release: existsSync(targetBinary(SERVER_BINARY, true)),
    debug: existsSync(targetBinary(SERVER_BINARY, false)),
  };
}

function tail(text: string, chars: number): string {
  return text.length > chars ? `${text.slice(-chars)}…` : text;
}

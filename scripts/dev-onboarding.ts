#!/usr/bin/env bun
/**
 * Open the real LiSCA Bun fullstack UI on the onboarding inspect page.
 *
 *   pnpm dev:onboarding
 *   pnpm dev:onboarding -- --step assays
 *
 * Starts the same Bun + Effect host as `pnpm dev` (no fixture workspace) and
 * opens `/onboarding?preview=<step>` so the right rail can jump between steps
 * without marking the tour complete.
 */
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

import { FULLSTACK_PORTS, ensureNativeAddon, startFullstack } from "./dev.ts";
import { spawnInherit } from "./node-run.ts";

const ONBOARDING_STEPS = ["field", "assays", "paper"] as const;
type OnboardingStep = (typeof ONBOARDING_STEPS)[number];

const root = resolve(import.meta.dirname, "..");
const PORT = FULLSTACK_PORTS.lisca;

function isStep(value: string): value is OnboardingStep {
  return (ONBOARDING_STEPS as readonly string[]).includes(value);
}

export function onboardingUsage(): string {
  return [
    "Open the LiSCA onboarding inspect page on the fullstack host.",
    "",
    "Usage:",
    "  pnpm dev:onboarding [--step <step>] [--port <port>] [--no-build]",
    "",
    `Steps:   ${ONBOARDING_STEPS.join(", ")}`,
    "",
    "Defaults: field, loopback port 18767.",
    "Preview mode never writes the onboarding-completed flag.",
    "",
    `UI:      http://127.0.0.1:${PORT}/onboarding?preview=field`,
  ].join("\n");
}

export function parseOnboardingArgs(
  argv: string[],
):
  | { ok: true; step: OnboardingStep; port: number; build: boolean }
  | { ok: false; help: boolean; error?: string } {
  let step: OnboardingStep = "field";
  let port = PORT;
  let build = true;
  let help = false;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i] ?? "";
    if (arg === "--") continue;
    if (arg === "--help" || arg === "-h") {
      help = true;
      continue;
    }
    if (arg === "--no-build") {
      build = false;
      continue;
    }
    const eq = arg.indexOf("=");
    const name = eq === -1 ? arg : arg.slice(0, eq);
    const inline = eq === -1 ? undefined : arg.slice(eq + 1);
    const take = (): string => {
      if (inline !== undefined) return inline;
      const next = argv[i + 1];
      if (!next || next.startsWith("-")) throw new Error(`Missing value for ${name}`);
      i += 1;
      return next;
    };
    if (name === "--step" || name === "-s") {
      const value = take();
      if (!isStep(value)) {
        return {
          ok: false,
          help: false,
          error: `Unknown step '${value}'. Use ${ONBOARDING_STEPS.join(" | ")}.`,
        };
      }
      step = value;
      continue;
    }
    if (name === "--port" || name === "-p") {
      const value = Number(take());
      if (!Number.isInteger(value) || value <= 0 || value > 65535) {
        return { ok: false, help: false, error: "Port must be an integer between 1 and 65535." };
      }
      port = value;
      continue;
    }
    throw new Error(`Unknown argument '${arg}'.`);
  }

  if (help) return { ok: false, help: true };
  return { ok: true, step, port, build };
}

export function onboardingUrl(port: number, step: OnboardingStep): string {
  return `http://127.0.0.1:${port}/onboarding?preview=${encodeURIComponent(step)}`;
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
    // Headless machines still print the URL.
  }
}

/** Start the fullstack host and open the onboarding preview URL. */
export async function runOnboarding(argv: string[], repoRoot = root): Promise<number> {
  let parsed: ReturnType<typeof parseOnboardingArgs>;
  try {
    parsed = parseOnboardingArgs(argv);
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    console.error(onboardingUsage());
    return 1;
  }
  if (!parsed.ok) {
    if (parsed.error) console.error(parsed.error);
    console.log(onboardingUsage());
    return parsed.help && !parsed.error ? 0 : 1;
  }

  if (parsed.build) ensureNativeAddon(repoRoot);

  const url = onboardingUrl(parsed.port, parsed.step);
  console.log(
    [
      "LiSCA onboarding preview",
      `Step      ${parsed.step}`,
      `UI        ${url}`,
      "Preview mode keeps localStorage untouched.",
    ].join("\n"),
  );

  const child = startFullstack({ port: parsed.port, root: repoRoot });
  void waitForUrl(url).then((ready) => {
    if (ready) openUrl(url);
    else console.warn(`[onboarding] ${url} did not answer before the open timeout.`);
  });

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
  const code = await runOnboarding(process.argv.slice(2));
  if (code !== 0) process.exit(code);
}

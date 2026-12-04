#!/usr/bin/env bun
/**
 * Open the real LiSCA Bun fullstack UI on a fixture workspace.
 *
 *   pnpm dev:mock
 *   pnpm dev:mock -- --assay killing-death-reporter --stage cropped
 *
 * This is not a demo app. It materializes `@lisca/fixtures` into `.mock`, then
 * starts the same Bun + Effect fullstack host as `pnpm dev` on the mock loopback
 * port and opens `/assay?workspace=...`. There is no Vite mock mode,
 * second UI, or Axum server.
 */
import { type ChildProcess } from "node:child_process";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

import { runSync, spawnInherit } from "./node-run.ts";

export const MOCK_ASSAYS = ["transfection", "killing-death-reporter"] as const;
/** `source` is an image folder, not a workspace, so the UI cannot open it. */
export const MOCK_STAGES = ["assay", "aligned", "cropped", "annotated", "analyzed"] as const;

export type MockAssay = (typeof MOCK_ASSAYS)[number];
export type MockStage = (typeof MOCK_STAGES)[number];

export type ParsedMockArgs =
  | {
      ok: true;
      assay: MockAssay;
      stage: MockStage;
      out: string;
      force: boolean;
    }
  | { ok: false; help: boolean; error?: string };

const root = resolve(import.meta.dirname, "..");
const MOCK_PORT = 18777;

export function defaultMockOut(repoRoot: string): string {
  return resolve(repoRoot, ".mock");
}

export function mockUsage(): string {
  return [
    "Open the real LiSCA fullstack UI on a fixture workspace.",
    "",
    "Usage:",
    "  pnpm dev:mock [--assay <assay>] [--stage <stage>] [--out <dir>] [--force]",
    "",
    `Assays:  ${MOCK_ASSAYS.join(", ")}`,
    `Stages:  ${MOCK_STAGES.join(", ")}`,
    "",
    "Defaults: transfection, analyzed, .mock (replaced each run).",
    "A custom --out is left alone unless you also pass --force.",
    "The source stage is not a workspace and cannot be opened.",
    "",
    `UI:      http://127.0.0.1:${MOCK_PORT}/assay`,
  ].join("\n");
}

function isAssay(value: string): value is MockAssay {
  return (MOCK_ASSAYS as readonly string[]).includes(value);
}

function isStage(value: string): value is MockStage {
  return (MOCK_STAGES as readonly string[]).includes(value);
}

export function parseMockArgs(argv: string[], repoRoot: string): ParsedMockArgs {
  let assay = "transfection";
  let stage = "analyzed";
  let out: string | undefined;
  let force = false;
  let help = false;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i] ?? "";
    if (arg === "--") continue;
    if (arg === "--help" || arg === "-h") {
      help = true;
      continue;
    }
    if (arg === "--force" || arg === "-f") {
      force = true;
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
    if (name === "--assay" || name === "-a") {
      assay = take();
      continue;
    }
    if (name === "--stage" || name === "-s") {
      stage = take();
      continue;
    }
    if (name === "--out" || name === "-o") {
      out = take();
      continue;
    }
    throw new Error(`Unknown argument '${arg}'.`);
  }

  if (help) return { ok: false, help: true };
  if (stage === "source") {
    return {
      ok: false,
      help: false,
      error: "The source stage is an image folder, not a workspace. Use assay or a later stage.",
    };
  }
  if (!isAssay(assay)) {
    return {
      ok: false,
      help: false,
      error: `Unknown assay '${assay}'. Use ${MOCK_ASSAYS.join(" | ")}.`,
    };
  }
  if (!isStage(stage)) {
    return {
      ok: false,
      help: false,
      error: `Unknown stage '${stage}'. Use ${MOCK_STAGES.join(" | ")}.`,
    };
  }

  const resolvedOut = out ? resolve(out) : defaultMockOut(repoRoot);
  return {
    ok: true,
    assay,
    stage,
    out: resolvedOut,
    force: force || out === undefined,
  };
}

/** Materialize the fixture and start the real fullstack host on the mock port. */
export function startMock(argv: string[], repoRoot = root): number {
  let parsed: ParsedMockArgs;
  try {
    parsed = parseMockArgs(argv, repoRoot);
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    console.error(mockUsage());
    return 1;
  }
  if (!parsed.ok) {
    if (parsed.error) console.error(parsed.error);
    console.log(mockUsage());
    return parsed.help && !parsed.error ? 0 : 1;
  }

  console.log(
    [
      `LiSCA fixture (${parsed.assay}, ${parsed.stage})`,
      `Workspace  ${parsed.out}`,
      `UI         http://127.0.0.1:${MOCK_PORT}/assay`,
      "The same Bun fullstack host opens this fixture; no Vite or Axum server is used.",
    ].join("\n"),
  );

  const fixtureArgs = [
    resolve(repoRoot, "scripts/run-jiti.ts"),
    resolve(repoRoot, "packages/fixtures/src/cli.ts"),
    "--assay",
    parsed.assay,
    "--stage",
    parsed.stage,
    "--out",
    parsed.out,
  ];
  if (parsed.force) fixtureArgs.push("--force");
  runSync(process.execPath, ["--experimental-strip-types", ...fixtureArgs], { cwd: repoRoot });

  const child: ChildProcess = spawnInherit(
    "bun",
    [
      resolve(repoRoot, "scripts/dev.ts"),
      "--port",
      String(MOCK_PORT),
      "--workspace",
      parsed.out,
      "--open",
    ],
    { cwd: repoRoot, env: process.env },
  );

  child.on("exit", (code) => {
    process.exit(code ?? 0);
  });
  const stop = (signal: NodeJS.Signals) => {
    if (child.exitCode === null && child.signalCode === null) child.kill(signal);
  };
  process.on("SIGINT", () => stop("SIGINT"));
  process.on("SIGTERM", () => stop("SIGTERM"));
  return 0;
}

const invoked =
  process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (invoked) {
  const code = startMock(process.argv.slice(2));
  if (code !== 0) process.exit(code);
}

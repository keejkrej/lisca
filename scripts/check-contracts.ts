#!/usr/bin/env bun
/**
 * Cross-cutting contract check.
 *
 * There is no OpenAPI/route parity target in the native runtime
 * (ADR-0037). This check keeps the one native interface honest and, while the
 * shared `@lisca/contracts` package still exists, runs its schema tests. It
 * never regenerates a removed HTTP route document.
 */
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { checkNativeInterface } from "./check-native-interface.ts";
import { runSync } from "./node-run.ts";

const root = resolve(import.meta.dirname, "..");

function main(): void {
  const iface = checkNativeInterface(root);
  console.log(
    `Native interface matches (${iface.bindingFunctions.length} functions, version ${iface.coreVersion}).`,
  );
  if (existsSync(resolve(root, "packages/contracts/package.json"))) {
    runSync(
      process.platform === "win32" ? "pnpm.cmd" : "pnpm",
      ["--filter", "@lisca/contracts", "test"],
      { cwd: root },
    );
  } else {
    console.log("No @lisca/contracts package; native interface only.");
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}

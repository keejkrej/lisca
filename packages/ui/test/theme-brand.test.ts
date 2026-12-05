import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Html } from "@effect/ui/html";
import { Schema } from "effect";
import { afterEach, describe, expect, it } from "vite-plus/test";

import { ShellThemeProvider } from "../src/shell/theme/shell-theme";
import { cleanupMounted, flushMicrotasks, mountTest } from "./render-helper";

const packageRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = resolve(packageRoot, "../..");

function readRepo(relativePath: string) {
  return readFileSync(resolve(repoRoot, relativePath), "utf8");
}

function appBlock(theme: string, app: "lisca") {
  const match = theme.match(new RegExp(`\\[data-lisca-app="${app}"\\] \\{([\\s\\S]*?)\\n\\}`));
  expect(match, `missing [data-lisca-app="${app}"] block`).not.toBeNull();
  return match![1];
}

afterEach(async () => {
  await cleanupMounted();
  delete document.documentElement.dataset.liscaApp;
});

const ThemeScopeHost = Html.component({
  name: "ThemeScopeHost",
  model: Schema.Struct({}),
  message: Schema.Never,
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) =>
    ShellThemeProvider(h, {
      props: { appId: "lisca", storageKey: "theme-brand-appid-test" },
      view: () => h.span.children("scoped"),
    }),
});

describe("app brand tokens", () => {
  const theme = readFileSync(resolve(packageRoot, "theme.css"), "utf8");
  const variables = readFileSync(
    resolve(packageRoot, "../design-tokens/generated/variables.css"),
    "utf8",
  );

  it("keeps GFP biological-only and distinct from the UI accent", () => {
    expect(variables).toMatch(/--instrument-gfp:\s*#10b981;/);
    expect(variables).toMatch(/--destructive:\s*#dc2626;/);
    expect(appBlock(variables, "lisca")).toMatch(/--lisca-brand:\s*#3b5cf6;/);
    expect(appBlock(variables, "lisca")).toMatch(/--lisca-brand-foreground:\s*#ffffff;/);
    expect(appBlock(variables, "lisca")).not.toMatch(/#10b981/);
    expect(variables).not.toMatch(/\.dark\[data-lisca-app="lisca"\]/);
    expect(appBlock(variables, "lisca")).not.toMatch(/#dc2626/);
    expect(theme).toMatch(
      /\[data-instrument-state-toggle\]\[aria-pressed="true"\] \{\s+background-color: var\(--selected\);\s+color: var\(--foreground\);\s*\}/,
    );
    expect(theme).toMatch(
      /\.lisca-instrument-toggle-indicator\[data-state="on"\] \{\s+background-color: var\(--primary\);/,
    );
  });

  it("sets data-lisca-app on the fullstack document root", () => {
    expect(readRepo("apps/server/src/fullstack/document.ts")).toContain(
      '<html data-lisca-app="lisca"',
    );
  });

  it("scopes documentElement from ShellThemeProvider and restores on unmount", async () => {
    expect(document.documentElement.dataset.liscaApp).toBeUndefined();

    const view = await mountTest(ThemeScopeHost, {});
    await flushMicrotasks();

    expect(document.documentElement.dataset.liscaApp).toBe("lisca");
    await view.unmount();
    expect(document.documentElement.dataset.liscaApp).toBeUndefined();
  });
});

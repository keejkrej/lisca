import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vite-plus/test";

import { renderVariablesCss } from "../src/render-css";
import { tokens } from "../src/tokens";

const packageRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = resolve(packageRoot, "../..");

describe("design tokens", () => {
  it("matches the generated stylesheet", () => {
    const generated = readFileSync(resolve(packageRoot, "generated/variables.css"), "utf8");
    expect(generated.replaceAll("\r\n", "\n")).toBe(renderVariablesCss());
  });

  it("uses the OpenCode accent and scheme-specific focus colors", () => {
    const css = renderVariablesCss();
    expect(tokens.brand.lisca).toBe("#3b5cf6");
    expect(tokens.brand.foreground).toBe("#ffffff");
    expect(css).toContain("--ring: #3b5cf6;");
    expect(css).toContain("--ring: #a2bcff;");
    expect(css).not.toContain("#3ddc97");
    expect(css).not.toContain(tokens.brandOnWhite.lisca);
    expect(css).not.toContain('.dark[data-lisca-app="lisca"]');
  });

  it("uses neutral action and selection fills in both schemes", () => {
    expect(tokens.light).toMatchObject({
      "--primary": "#242424",
      "--primary-foreground": "#ffffff",
      "--selected": "#f2f2f2",
      "--selected-tile": "#eeeeee",
    });
    expect(tokens.dark).toMatchObject({
      "--primary": "#5c5c5c",
      "--primary-foreground": "#ffffff",
      "--selected": "#2e2e2e",
      "--selected-tile": "#3a3a3a",
    });
  });

  it("does not repeat semantic color assignments in the UI theme", () => {
    const theme = readFileSync(resolve(repoRoot, "packages/ui/theme.css"), "utf8");
    expect(theme).toContain('@import "@lisca/design-tokens/variables.css"');
    expect(theme).not.toMatch(/--background\s*:/);
    expect(theme).not.toMatch(/--lisca-brand\s*:/);
    expect(theme).not.toMatch(/--instrument-gfp\s*:/);
    expect(theme).not.toMatch(/#[0-9a-fA-F]{3,8}/);
  });
});

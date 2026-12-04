import { readFileSync } from "node:fs";
import { describe, expect, it } from "vite-plus/test";
import {
  checkRunePins,
  RUNE_PATCHES,
  RUNE_REPO,
  RUNE_REV,
  workspaceMemberPaths,
  type WorkspaceManifest,
} from "./check-rune-pins.ts";

const patchLines = RUNE_PATCHES.map(
  (name) => `${name} = { git = "${RUNE_REPO}", rev = "${RUNE_REV}" }`,
).join("\n");

function manifest(runeRev = RUNE_REV, patches = patchLines): string {
  return `[workspace]
members = []

[workspace.dependencies]
rune = { git = "${RUNE_REPO}", rev = "${runeRev}", default-features = false }

[patch.crates-io]
${patches}
`;
}

function member(path: string, dependencies: string): WorkspaceManifest {
  return {
    path,
    toml: `[package]
name = "member"

[dependencies]
${dependencies}
`,
  };
}

function memberBody(path: string, body: string): WorkspaceManifest {
  return {
    path,
    toml: `[package]
name = "member"

${body}
`,
  };
}

function repositoryManifests(): WorkspaceManifest[] {
  const root = readFileSync("Cargo.toml", "utf8");
  return workspaceMemberPaths(root).map((path) => ({
    path: `${path}/Cargo.toml`,
    toml: readFileSync(`${path}/Cargo.toml`, "utf8"),
  }));
}

describe("Rune pins", () => {
  it("accepts one revision across the dependency and every patch", () => {
    expect(checkRunePins(manifest())).toEqual([]);
  });

  it("rejects a Rune dependency on another revision", () => {
    const issues = checkRunePins(manifest("deadbeef"));
    expect(issues).toHaveLength(1);
    expect(issues[0]!.message).toMatch(/pins deadbeef, expected/);
  });

  it("rejects a patch on another revision", () => {
    const drift = patchLines.replace(/(winit = .*rev = ")[^"]+/, `$1deadbeef`);
    const issues = checkRunePins(manifest(RUNE_REV, drift));
    expect(issues).toHaveLength(1);
    expect(issues[0]!.message).toMatch(/winit pins deadbeef/);
  });

  it("rejects a missing patch", () => {
    const missing = patchLines.split("\n").slice(1).join("\n");
    const issues = checkRunePins(manifest(RUNE_REV, missing));
    expect(issues.map((issue) => issue.message).join("\n")).toMatch(
      /missing the Rune patch for accesskit_atspi_common/,
    );
  });

  it("rejects Rune patches that live outside patch.crates-io", () => {
    const otherRegistry = `[patch."https://example.invalid/not-crates-io"]
${patchLines}
`;
    const toml = manifest().replace(/\[patch\.crates-io\][\s\S]*$/, otherRegistry);
    const issues = checkRunePins(toml);
    expect(issues).toHaveLength(RUNE_PATCHES.length);
    for (const name of RUNE_PATCHES) {
      expect(
        issues.some((issue) => issue.message.includes(`missing the Rune patch for ${name}`)),
      ).toBe(true);
    }
  });

  it("rejects a Rune patch on another revision in an unrelated registry", () => {
    const otherRegistry = `[patch."https://example.invalid/not-crates-io"]
wgpu-hal = { git = "${RUNE_REPO}", rev = "deadbeef" }
`;
    const issues = checkRunePins(`${manifest()}\n${otherRegistry}`);
    expect(issues).toHaveLength(1);
    expect(issues[0]!.message).toMatch(/wgpu-hal pins deadbeef, expected/);
  });

  it("rejects a local path stand-in", () => {
    const local = `rune = { path = "../rune" }`;
    const issues = checkRunePins(manifest().replace(/rune = \{ git.*$/m, local));
    expect(issues.map((issue) => issue.message).join("\n")).toMatch(
      /no .* dependency was found|local path/,
    );
  });

  it("accepts a member that inherits Rune and keeps repo-internal path deps", () => {
    const runeMember = member(
      "apps/desktop/rune/Cargo.toml",
      `rune.workspace = true
lisca-native = { path = "../../../crates/lisca-native" }`,
    );
    expect(checkRunePins(manifest(), RUNE_REV, [runeMember])).toEqual([]);
  });

  it("rejects a member local path stand-in", () => {
    const nested = member("apps/desktop/rune/Cargo.toml", `rune = { path = "../rune" }`);
    const issues = checkRunePins(manifest(), RUNE_REV, [nested]);
    expect(issues).toHaveLength(1);
    expect(issues[0]!.file).toBe("apps/desktop/rune/Cargo.toml");
    expect(issues[0]!.message).toMatch(/rune uses a local path/);
  });

  it("rejects a malicious nested member path stand-in", () => {
    const nested = member(
      "apps/desktop/rune/vendor/Cargo.toml",
      `rune = { path = "../../../../tmp/rune" }`,
    );
    const issues = checkRunePins(manifest(), RUNE_REV, [nested]);
    expect(issues.map((issue) => issue.file)).toEqual(["apps/desktop/rune/vendor/Cargo.toml"]);
    expect(issues[0]!.message).toMatch(/local path/);
  });

  it("rejects a member Rune Git source from another repository", () => {
    const nested = member(
      "apps/desktop/rune/Cargo.toml",
      `rune = { git = "https://github.com/evil/rune", rev = "${RUNE_REV}" }`,
    );
    const issues = checkRunePins(manifest(), RUNE_REV, [nested]);
    expect(issues.map((issue) => issue.message).join("\n")).toMatch(
      /must use https:\/\/github\.com\/anomalyco\/rune/,
    );
  });

  it("rejects a member Rune dependency on another revision", () => {
    const nested = member(
      "apps/desktop/rune/Cargo.toml",
      `rune = { git = "${RUNE_REPO}", rev = "deadbeef" }`,
    );
    const issues = checkRunePins(manifest(), RUNE_REV, [nested]);
    expect(issues.map((issue) => issue.message).join("\n")).toMatch(/pins deadbeef, expected/);
  });

  it("rejects a member Rune patch with a local path", () => {
    const nested = member("apps/desktop/rune/Cargo.toml", `winit = { path = "../winit" }`);
    const issues = checkRunePins(manifest(), RUNE_REV, [nested]);
    expect(issues.map((issue) => issue.message).join("\n")).toMatch(/winit uses a local path/);
  });

  it("accepts a root [dependencies.rune] section table", () => {
    const root = `[workspace]
members = []

[dependencies.rune]
git = "${RUNE_REPO}"
rev = "${RUNE_REV}"
default-features = false

[patch.crates-io]
${patchLines}
`;
    expect(checkRunePins(root)).toEqual([]);
  });

  it("accepts a member [dependencies.rune] section table", () => {
    const runeMember = memberBody(
      "apps/desktop/rune/Cargo.toml",
      `[dependencies.rune]
git = "${RUNE_REPO}"
rev = "${RUNE_REV}"
`,
    );
    expect(checkRunePins(manifest(), RUNE_REV, [runeMember])).toEqual([]);
  });

  it("accepts a member Rune dependency in a multiline inline table", () => {
    const runeMember = member(
      "apps/desktop/rune/Cargo.toml",
      `rune = {
  git = "${RUNE_REPO}",
  rev = "${RUNE_REV}",
}`,
    );
    expect(checkRunePins(manifest(), RUNE_REV, [runeMember])).toEqual([]);
  });

  it("rejects a member [dependencies.rune] section table on another revision", () => {
    const runeMember = memberBody(
      "apps/desktop/rune/Cargo.toml",
      `[dependencies.rune]
git = "${RUNE_REPO}"
rev = "deadbeef"
`,
    );
    const issues = checkRunePins(manifest(), RUNE_REV, [runeMember]);
    expect(issues).toHaveLength(1);
    expect(issues[0]!.message).toMatch(/rune pins deadbeef, expected/);
  });

  it("rejects a multiline inline Rune table on another revision", () => {
    const runeMember = member(
      "apps/desktop/rune/Cargo.toml",
      `rune = {
  git = "${RUNE_REPO}",
  rev = "deadbeef",
}`,
    );
    const issues = checkRunePins(manifest(), RUNE_REV, [runeMember]);
    expect(issues).toHaveLength(1);
    expect(issues[0]!.message).toMatch(/rune pins deadbeef, expected/);
  });

  it("rejects an aliased Rune dependency with a local path", () => {
    const nested = member(
      "apps/desktop/rune/Cargo.toml",
      `rune-alias = { package = "rune", path = "../rune" }`,
    );
    const issues = checkRunePins(manifest(), RUNE_REV, [nested]);
    expect(issues).toHaveLength(1);
    expect(issues[0]!.message).toMatch(/rune uses a local path/);
  });

  it("accepts an aliased Rune dependency that inherits the workspace pin", () => {
    const nested = member(
      "apps/desktop/rune/Cargo.toml",
      `rune-alias = { package = "rune", workspace = true }`,
    );
    expect(checkRunePins(manifest(), RUNE_REV, [nested])).toEqual([]);
  });

  it("accepts a matching Rune Git pin declared through an alias", () => {
    const nested = member(
      "apps/desktop/rune/Cargo.toml",
      `rune-alias = { package = "rune", git = "${RUNE_REPO}", rev = "${RUNE_REV}" }`,
    );
    expect(checkRunePins(manifest(), RUNE_REV, [nested])).toEqual([]);
  });

  it("rejects a Rune alias on another revision", () => {
    const nested = member(
      "apps/desktop/rune/Cargo.toml",
      `rune-alias = { package = "rune", git = "${RUNE_REPO}", rev = "deadbeef" }`,
    );
    const issues = checkRunePins(manifest(), RUNE_REV, [nested]);
    expect(issues).toHaveLength(1);
    expect(issues[0]!.message).toMatch(/rune pins deadbeef, expected/);
  });

  it("checks dev, build, and target-specific dependency tables", () => {
    const nested = memberBody(
      "apps/desktop/rune/Cargo.toml",
      `[dependencies]
rune.workspace = true

[dev-dependencies]
winit = { path = "../winit" }

[build-dependencies]
naga = { git = "https://github.com/evil/naga", rev = "${RUNE_REV}" }

[target.'cfg(unix)'.dependencies]
sctk-adwaita = { path = "../sctk-adwaita" }
`,
    );
    const issues = checkRunePins(manifest(), RUNE_REV, [nested]);
    expect(issues.map((issue) => issue.message).join("\n")).toMatch(
      /winit uses a local path[\s\S]*naga must use https:\/\/github\.com\/anomalyco\/rune[\s\S]*sctk-adwaita uses a local path/,
    );
  });

  it("keeps the repository's own manifests valid", () => {
    const toml = readFileSync("Cargo.toml", "utf8");
    const members = repositoryManifests();
    expect(members.length).toBeGreaterThan(0);
    expect(checkRunePins(toml, RUNE_REV, members)).toEqual([]);
  });
});

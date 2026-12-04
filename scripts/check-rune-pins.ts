#!/usr/bin/env node
/**
 * Guard the Rune pins in the workspace.
 *
 * Rune is consumed from a Git revision, and so is every vendored crate Rune needs patched
 * (wgpu-hal, winit, sctk-adwaita, parley_engine, naga, accesskit_*). A dependency's `[patch]`
 * does not apply to the workspace that consumes it, so the root manifest repeats them. If one
 * entry drifts to another revision, two copies of Rune's tree resolve and the build breaks in
 * ways that are hard to read.
 *
 * Every workspace member is checked too. A member may inherit `rune.workspace = true`, but it may
 * not replace Rune with a local path or a different Git source. Normal repo-internal path
 * dependencies between LiSCA crates stay valid.
 *
 * Usage:
 *   node --experimental-strip-types scripts/check-rune-pins.ts
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { parse, type TomlTable, type TomlValue } from "smol-toml";

/** The one Rune revision the LiSCA native shell builds against. */
export const RUNE_REV = "a1f39c706320c8dea5d7832fb9ddd39b0a19975d";
/** The Rune repository every Rune Git entry must name. */
export const RUNE_REPO = "https://github.com/anomalyco/rune";
/** Vendored Rune crates that must be patched from the same repository and revision. */
export const RUNE_PATCHES = [
  "accesskit_atspi_common",
  "accesskit_macos",
  "accesskit_windows",
  "naga",
  "parley_engine",
  "sctk-adwaita",
  "wgpu-hal",
  "winit",
] as const;

const ROOT_MANIFEST = "Cargo.toml";
const RUNE_PACKAGES = new Set<string>(["rune", ...RUNE_PATCHES]);
/** Only `[patch.crates-io]` entries stand in for the required crates.io patches. */
const CRATES_IO_REGISTRY = "crates-io";

export interface RunePinIssue {
  /** Manifest path relative to the workspace root. */
  file: string;
  line: number;
  message: string;
}

/** One workspace member's manifest, as read by the caller. */
export interface WorkspaceManifest {
  readonly path: string;
  readonly toml: string;
}

/** The three dependency table names a manifest may use at any level. */
const DEPENDENCY_TABLES = ["dependencies", "dev-dependencies", "build-dependencies"] as const;

/** One dependency declaration, located by the table it appears in and its key. */
interface DependencyEntry {
  readonly key: string;
  /** The table path, such as `["dependencies"]` or `["workspace", "dependencies"]`. */
  readonly table: readonly string[];
  /** The declaration value: a version string or an inline/section table. */
  readonly value: TomlValue;
  /** Whether this entry lives under any `[patch.<registry>]` table. */
  readonly patch: boolean;
}

function isTable(value: TomlValue | undefined): value is TomlTable {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function stringField(entry: DependencyEntry, field: string): string | undefined {
  if (!isTable(entry.value)) return undefined;
  const value = entry.value[field];
  return typeof value === "string" ? value : undefined;
}

/** The crate a declaration actually names, following `package = "..."` aliases. */
function packageName(entry: DependencyEntry): string {
  return stringField(entry, "package") ?? entry.key;
}

function inheritsWorkspace(entry: DependencyEntry): boolean {
  return isTable(entry.value) && entry.value.workspace === true;
}

function addDependencyTable(
  entries: DependencyEntry[],
  table: readonly string[],
  value: TomlValue | undefined,
  patch: boolean,
): void {
  if (!isTable(value)) return;
  for (const [key, declaration] of Object.entries(value)) {
    if (typeof declaration === "string" || isTable(declaration)) {
      entries.push({ key, table, value: declaration, patch });
    }
  }
}

/** Every dependency declaration in a parsed manifest, including target-specific tables. */
function dependencyEntries(manifest: TomlTable): DependencyEntry[] {
  const entries: DependencyEntry[] = [];
  for (const table of DEPENDENCY_TABLES) {
    addDependencyTable(entries, [table], manifest[table], false);
  }

  const workspace = manifest.workspace;
  if (isTable(workspace)) {
    addDependencyTable(entries, ["workspace", "dependencies"], workspace.dependencies, false);
  }

  const patch = manifest.patch;
  if (isTable(patch)) {
    for (const [registry, table] of Object.entries(patch)) {
      addDependencyTable(entries, ["patch", registry], table, true);
    }
  }

  const target = manifest.target;
  if (isTable(target)) {
    for (const [name, table] of Object.entries(target)) {
      if (!isTable(table)) continue;
      for (const suffix of DEPENDENCY_TABLES) {
        addDependencyTable(entries, ["target", name, suffix], table[suffix], false);
      }
    }
  }

  return entries;
}

/** Normalize a table header so quoted, dotted, and spaced spellings compare equal. */
function normalizeHeader(header: string): string {
  return header.replace(/["'\s]/g, "");
}

function keyPattern(key: string): RegExp {
  const escaped = key.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`^\\s*(?:${escaped}|"${escaped}"|'${escaped}')\\s*[.=]`);
}

/**
 * Best-effort source line for a dependency, for diagnostics.
 *
 * Validation uses the parsed manifest; this only re-finds the declaration so an issue points at
 * the right place. Falls back to the file start when the declaration cannot be located.
 */
function dependencyLine(toml: string, table: readonly string[], key: string): number {
  const lines = toml.split(/\r?\n/);
  const wanted = normalizeHeader(table.join("."));
  const headerPattern = /^\s*\[([^\]]+)\]\s*(?:#.*)?$/;
  const entry = keyPattern(key);
  let inTable = false;
  for (let index = 0; index < lines.length; index++) {
    const header = headerPattern.exec(lines[index]!);
    if (header) {
      inTable = normalizeHeader(header[1]!) === wanted;
      continue;
    }
    if (inTable && entry.test(lines[index]!)) return index + 1;
  }

  // `[dependencies.rune]` style headers declare the crate once more.
  const full = normalizeHeader([...table, key].join("."));
  for (let index = 0; index < lines.length; index++) {
    const header = headerPattern.exec(lines[index]!);
    if (header && normalizeHeader(header[1]!) === full) return index + 1;
  }
  return 1;
}

function normalizeRepo(repo: string): string {
  return repo.replace(/\/+$/, "").replace(/\.git$/, "");
}

/**
 * Member paths declared by the root manifest's `[workspace] members` array.
 *
 * The current manifest lists plain paths, so a small scan is enough; globs would simply not be
 * matched by the CLI's manifest reader.
 */
export function workspaceMemberPaths(rootToml: string): string[] {
  const start = rootToml.search(/^\s*\[workspace\]\s*$/m);
  if (start === -1) return [];
  const rest = rootToml.slice(start);
  const nextHeader = rest.slice(1).search(/^\s*\[/m);
  const body = nextHeader === -1 ? rest : rest.slice(0, nextHeader + 1);
  const members = /members\s*=\s*\[([\s\S]*?)\]/.exec(body);
  if (!members) return [];
  return [...members[1].matchAll(/"([^"]+)"/g)].map((match) => match[1]!);
}

function checkManifest(
  toml: string,
  expectedRev: string,
  file: string,
  root: boolean,
): RunePinIssue[] {
  let manifest: TomlTable;
  try {
    manifest = parse(toml);
  } catch (cause) {
    return [{ file, line: 1, message: `manifest is not valid TOML: ${String(cause)}` }];
  }

  const entries = dependencyEntries(manifest);
  const issues: RunePinIssue[] = [];
  const issue = (entry: DependencyEntry, message: string) =>
    issues.push({ file, line: dependencyLine(toml, entry.table, entry.key), message });
  const issueAtStart = (message: string) => issues.push({ file, line: 1, message });

  const patched = new Set(
    entries
      .filter((entry) => entry.patch && entry.table[1] === CRATES_IO_REGISTRY)
      .map((entry) => packageName(entry)),
  );

  const hasRuneDependency = entries.some(
    (entry) =>
      !entry.patch && packageName(entry) === "rune" && stringField(entry, "git") !== undefined,
  );
  if (root && !hasRuneDependency) {
    issueAtStart(`no ${RUNE_REPO} dependency was found`);
  }

  for (const entry of entries) {
    const name = packageName(entry);
    const isRunePackage = RUNE_PACKAGES.has(name);
    const git = stringField(entry, "git");
    const rev = stringField(entry, "rev");
    const hasPath = stringField(entry, "path") !== undefined;

    if (isRunePackage && hasPath) {
      issue(entry, `${name} uses a local path; pin the Git revision instead`);
      continue;
    }

    if (isRunePackage && !entry.patch) {
      if (git === undefined && !inheritsWorkspace(entry)) {
        issue(entry, `${name} must use workspace = true or the pinned Rune Git revision`);
      }
    }

    if (isRunePackage && entry.patch && git === undefined) {
      issue(entry, `${name} must be patched from ${RUNE_REPO}`);
      continue;
    }

    if (git !== undefined) {
      const normalized = normalizeRepo(git);
      const isRuneSource =
        isRunePackage || normalized === RUNE_REPO || normalized.endsWith("/rune");
      if (!isRuneSource) continue;
      if (normalized !== RUNE_REPO) {
        issue(entry, `${name} must use ${RUNE_REPO}`);
      } else if (rev === undefined) {
        issue(entry, `${name} has no pinned rev`);
      } else if (rev !== expectedRev) {
        issue(entry, `${name} pins ${rev}, expected ${expectedRev}`);
      }
    }
  }

  if (root) {
    for (const name of RUNE_PATCHES) {
      if (!patched.has(name)) {
        issueAtStart(`[patch.crates-io] is missing the Rune patch for ${name}`);
      }
    }
  }

  return issues;
}

/**
 * Report every Rune pin that is missing, on another revision, or replaced by a local path.
 *
 * `rootToml` is the workspace root `Cargo.toml` text; `members` are the manifests named by its
 * `[workspace] members` list. `expectedRev` lets a test exercise failures; the CLI always passes
 * {@link RUNE_REV}.
 */
export function checkRunePins(
  rootToml: string,
  expectedRev = RUNE_REV,
  members: ReadonlyArray<WorkspaceManifest> = [],
): RunePinIssue[] {
  return [
    ...checkManifest(rootToml, expectedRev, ROOT_MANIFEST, true),
    ...members.flatMap((member) => checkManifest(member.toml, expectedRev, member.path, false)),
  ];
}

function readMemberManifests(
  rootToml: string,
  root: string,
): { readonly members: WorkspaceManifest[]; readonly issues: RunePinIssue[] } {
  const members: WorkspaceManifest[] = [];
  const issues: RunePinIssue[] = [];
  for (const member of workspaceMemberPaths(rootToml)) {
    const manifestPath = `${member}/Cargo.toml`;
    try {
      members.push({
        path: manifestPath,
        toml: readFileSync(resolve(root, manifestPath), "utf8"),
      });
    } catch (cause) {
      issues.push({
        file: manifestPath,
        line: 1,
        message: `workspace member manifest could not be read: ${String(cause)}`,
      });
    }
  }
  return { members, issues };
}

function main(): void {
  const root = process.cwd();
  const manifest = readFileSync(resolve(root, ROOT_MANIFEST), "utf8");
  const { members, issues: readIssues } = readMemberManifests(manifest, root);
  const issues = [...readIssues, ...checkRunePins(manifest, RUNE_REV, members)];
  if (issues.length > 0) {
    for (const issue of issues) {
      console.error(`${issue.file}:${issue.line}: ${issue.message}`);
    }
    process.exit(1);
  }
  console.log(
    `Rune pins agree across ${members.length + 1} manifests: ` +
      `${RUNE_PATCHES.length} patches at ${RUNE_REV.slice(0, 12)}.`,
  );
}

if (process.argv[1]?.endsWith("check-rune-pins.ts")) {
  main();
}

#!/usr/bin/env node
/**
 * Verify that a Git release tag matches every release-bearing LiSCA desktop manifest.
 *
 * Usage:
 *   node --experimental-strip-types scripts/check-release-version.ts lisca-v0.6.1
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const RELEASE_TAG_PREFIX = "lisca";
const SEMVER =
  /(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?/;

export type DesktopProduct = typeof RELEASE_TAG_PREFIX;

export interface ParsedReleaseTag {
  product: DesktopProduct;
  version: string;
}

export interface ReleaseVersionEntry {
  path: string;
  version: string;
}

function releaseTagPattern(): RegExp {
  return new RegExp(`^(?<product>${RELEASE_TAG_PREFIX})-v${SEMVER.source}$`);
}

export function parseReleaseTag(tag: string): ParsedReleaseTag {
  const match = releaseTagPattern().exec(tag);
  if (!match?.groups?.product) {
    throw new Error(
      `Release tag must be valid SemVer prefixed with lisca (lisca-vX.Y.Z). Notebook tags are notebooks-vX.Y.Z and are not a desktop release; received "${tag}".`,
    );
  }
  const product = match.groups.product as DesktopProduct;
  const version = tag.slice(tag.indexOf("-v") + 2);
  return { product, version };
}

export function versionFromReleaseTag(tag: string): string {
  return parseReleaseTag(tag).version;
}

function readJsonVersion(path: string): string {
  const contents = JSON.parse(readFileSync(path, "utf8")) as { version?: unknown };
  if (typeof contents.version !== "string") {
    throw new Error(`Missing string version in ${path}.`);
  }
  return contents.version;
}

export function desktopReleaseVersions(root: string): ReleaseVersionEntry[] {
  const desktopRoot = resolve(root, "apps", "desktop");
  const packageJson = resolve(desktopRoot, "package.json");
  // The canonical release identity. The Rune shell and the native packager
  // read this file; no Tauri manifest takes part in a release bump.
  const productJson = resolve(desktopRoot, "product.json");
  return [
    { path: packageJson, version: readJsonVersion(packageJson) },
    { path: productJson, version: readJsonVersion(productJson) },
  ];
}

export function assertReleaseVersions(tag: string, entries: ReleaseVersionEntry[]): string {
  const expected = versionFromReleaseTag(tag);
  const mismatches = entries.filter((entry) => entry.version !== expected);
  if (mismatches.length > 0) {
    const details = mismatches.map((entry) => `  ${entry.path}: ${entry.version}`).join("\n");
    throw new Error(`Release ${tag} requires desktop version ${expected}; mismatches:\n${details}`);
  }
  return expected;
}

function main(): void {
  const tag = process.argv[2];
  if (!tag) {
    console.error("Usage: check-release-version.ts <lisca-vX.Y.Z>");
    process.exit(2);
  }

  const root = resolve(import.meta.dirname, "..");
  try {
    parseReleaseTag(tag);
    const version = assertReleaseVersions(tag, desktopReleaseVersions(root));
    console.log(`LiSCA release manifests match ${tag} (${version}).`);
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}

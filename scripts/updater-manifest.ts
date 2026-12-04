/**
 * Build the static updater manifest for the LiSCA desktop app.
 *
 * LiSCA has one version and one canonical GitHub Release feed (`lisca-update`).
 * A version tag uploads installers; this manifest points at those files.
 *
 * Existing Studio installs still check `studio-update`, so every manifest is
 * also published unchanged to that temporary legacy feed. Both feeds therefore
 * point at the same `lisca-v*` signed assets. Do not reintroduce `studio-v*`
 * release tags, Studio app builds, or any other legacy product channel.
 */
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { parseReleaseTag, type DesktopProduct } from "./check-release-version.ts";

export interface UpdaterPayload {
  name: string;
  signature: string;
}

export interface UpdaterManifest {
  version: string;
  notes: string;
  pub_date: string;
  platforms: Record<string, { signature: string; url: string }>;
}

const PRODUCT_LABEL: Record<DesktopProduct, string> = {
  lisca: "LiSCA",
};

const REQUIRED_PLATFORMS = ["darwin-aarch64", "windows-x86_64", "linux-x86_64"] as const;

/**
 * Temporary legacy feed for already-installed Studio clients. It receives the
 * exact same `latest.json` as `lisca-update`, so its assets stay on `lisca-v*`
 * releases. Remove it once those clients have migrated.
 */
export const LEGACY_STUDIO_UPDATE_CHANNEL = "studio-update";

/** One GitHub Release used as a static updater feed. */
export interface UpdaterFeed {
  /** GitHub Release tag that holds `latest.json`. */
  tag: string;
  /** Release title used only when the feed release is first created. */
  title: string;
  /** Release notes used only when the feed release is first created. */
  notes: string;
  /** True for the temporary old-client feed. */
  legacy: boolean;
}

export function updateChannelTag(product: DesktopProduct): string {
  return `${product}-update`;
}

/**
 * Every feed that receives the same generated `latest.json`. The canonical
 * LiSCA feed comes first; the temporary Studio feed follows it. Keeping this as
 * data (rather than a shell loop in the workflow) means tests can lock the set
 * and the upload step stays a single pass.
 */
export function updaterFeeds(product: DesktopProduct): UpdaterFeed[] {
  const label = PRODUCT_LABEL[product];
  return [
    {
      tag: updateChannelTag(product),
      title: `${label} updates`,
      notes: `Update feed for ${label}. Installers stay on the versioned release.`,
      legacy: false,
    },
    {
      tag: LEGACY_STUDIO_UPDATE_CHANNEL,
      title: "Studio updates (legacy)",
      notes: `Temporary legacy Studio update feed. It points at the same ${label} installers so existing Studio clients discover the ${label} release. Installers stay on the versioned release.`,
      legacy: true,
    },
  ];
}

/** Release builds sign updater artifacts. Every other build clears the feed. */
export function tauriUpdaterBuildConfig(releaseArtifacts: boolean): Record<string, unknown> {
  // The macOS updater archive is produced from the `app` target. A dmg-only
  // bundle signs the disk image and then warns that no updater artifact exists.
  if (releaseArtifacts) {
    return {
      bundle: {
        createUpdaterArtifacts: true,
        targets: ["app", "dmg", "nsis", "appimage"],
      },
    };
  }
  return { plugins: { updater: { endpoints: [] } } };
}

export function updaterPlatform(name: string): string | null {
  const lower = name.toLowerCase();
  const os = lower.endsWith(".app.tar.gz")
    ? "darwin"
    : lower.endsWith(".exe")
      ? "windows"
      : lower.endsWith(".appimage")
        ? "linux"
        : null;
  if (!os) return null;
  // Tauri omits the architecture from "<Product>.app.tar.gz". The release job
  // stamps `_aarch64` onto that archive before upload. An unstamped name fails
  // here so a partial feed is not published.
  const arch =
    name.includes("aarch64") || name.includes("arm64")
      ? "aarch64"
      : name.includes("x86_64") || name.includes("x64") || name.includes("amd64")
        ? "x86_64"
        : null;
  if (!arch) {
    throw new Error(
      `Cannot tell the architecture of updater asset "${name}". Stamp the macOS archive with _aarch64 before upload.`,
    );
  }
  return `${os}-${arch}`;
}

export function buildUpdaterManifest(input: {
  version: string;
  notes: string;
  pubDate: string;
  tag: string;
  owner: string;
  repo: string;
  files: UpdaterPayload[];
}): UpdaterManifest {
  const platforms: UpdaterManifest["platforms"] = {};
  for (const file of input.files) {
    const platform = updaterPlatform(file.name);
    if (!platform) continue;
    const signature = file.signature.trim();
    if (!signature) throw new Error(`Missing signature for ${file.name}.`);
    if (platforms[platform]) {
      throw new Error(`Update manifest already has ${platform} (${file.name}).`);
    }
    const url = `https://github.com/${input.owner}/${input.repo}/releases/download/${encodeURIComponent(input.tag)}/${encodeURIComponent(file.name)}`;
    platforms[platform] = { signature, url };
  }
  for (const platform of REQUIRED_PLATFORMS) {
    if (!platforms[platform]) throw new Error(`Update manifest is missing ${platform}.`);
  }
  return {
    version: input.version,
    notes: input.notes,
    pub_date: input.pubDate,
    platforms,
  };
}

function arg(name: string): string {
  const index = process.argv.indexOf(name);
  const value = index >= 0 ? process.argv[index + 1] : undefined;
  if (!value) throw new Error(`Missing ${name}.`);
  return value;
}

function gh(args: string[]): string {
  const result = spawnSync("gh", args, { encoding: "utf8" });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(result.stderr || `gh ${args.join(" ")} failed`);
  }
  return result.stdout;
}

function ensureRelease(feed: UpdaterFeed, ownerRepo: string): void {
  const view = spawnSync("gh", ["release", "view", feed.tag, "--repo", ownerRepo], {
    encoding: "utf8",
  });
  if (view.status === 0) return;
  const target = process.env.GITHUB_SHA;
  if (!target) {
    throw new Error(`GITHUB_SHA is required to create the ${feed.tag} update feed.`);
  }
  gh([
    "release",
    "create",
    feed.tag,
    "--repo",
    ownerRepo,
    "--target",
    target,
    "--latest=false",
    "--title",
    feed.title,
    "--notes",
    feed.notes,
  ]);
}

function main(): void {
  const tag = arg("--tag");
  const parsed = parseReleaseTag(tag);
  const ownerRepo = arg("--repo");
  const [owner, repo] = ownerRepo.split("/");
  if (!owner || !repo) throw new Error(`--repo must be owner/name; received "${ownerRepo}".`);

  const listed = JSON.parse(
    gh(["release", "view", tag, "--repo", ownerRepo, "--json", "assets"]),
  ) as { assets: { name: string }[] };
  const sigDir = mkdtempSync(join(tmpdir(), "lisca-updater-"));
  gh([
    "release",
    "download",
    tag,
    "--repo",
    ownerRepo,
    "--pattern",
    "*.sig",
    "--dir",
    sigDir,
    "--clobber",
  ]);

  const files: UpdaterPayload[] = [];
  for (const asset of listed.assets) {
    if (!updaterPlatform(asset.name)) continue;
    files.push({
      name: asset.name,
      signature: readFileSync(join(sigDir, `${asset.name}.sig`), "utf8"),
    });
  }
  const manifest = buildUpdaterManifest({
    version: parsed.version,
    notes: `${PRODUCT_LABEL[parsed.product]} ${parsed.version}`,
    pubDate: new Date().toISOString(),
    tag,
    owner,
    repo,
    files,
  });
  const manifestPath = join(sigDir, "latest.json");
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);

  for (const feed of updaterFeeds(parsed.product)) {
    ensureRelease(feed, ownerRepo);
    // The same manifest, with the same lisca-v* asset URLs, goes to every feed.
    gh(["release", "upload", feed.tag, manifestPath, "--repo", ownerRepo, "--clobber"]);
    console.log(
      `Published ${feed.tag}/latest.json for ${tag}${feed.legacy ? " (legacy Studio feed)" : ""}.`,
    );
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

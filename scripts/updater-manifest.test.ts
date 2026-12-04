import { describe, expect, it } from "vite-plus/test";

import {
  buildUpdaterManifest,
  LEGACY_STUDIO_UPDATE_CHANNEL,
  tauriUpdaterBuildConfig,
  updateChannelTag,
  updaterFeeds,
  updaterPlatform,
} from "./updater-manifest.ts";

const files = [
  { name: "LiSCA_aarch64.app.tar.gz", signature: "mac-sig\n" },
  { name: "LiSCA_0.6.1_aarch64.dmg", signature: "dmg-sig" },
  { name: "LiSCA_0.6.1_x64-setup.exe", signature: "win-sig" },
  { name: "LiSCA_0.6.1_amd64.AppImage", signature: "linux-sig" },
];

describe("updater manifest", () => {
  it("publishes to the LiSCA feed and the temporary legacy Studio feed", () => {
    expect(updateChannelTag("lisca")).toBe("lisca-update");
    expect(LEGACY_STUDIO_UPDATE_CHANNEL).toBe("studio-update");
    const feeds = updaterFeeds("lisca");
    expect(feeds.map((feed) => feed.tag)).toEqual(["lisca-update", "studio-update"]);
    expect(feeds[0]?.legacy).toBe(false);
    expect(feeds[1]?.legacy).toBe(true);
    expect(feeds[1]?.title).toContain("legacy");
    expect(feeds[1]?.notes).toContain("legacy");
  });

  it("does not restore legacy product tags or channels", () => {
    const tags = updaterFeeds("lisca").map((feed) => feed.tag);
    expect(tags).not.toContain("aligner-update");
    expect(tags).not.toContain("annotator-update");
    expect(tags.some((tag) => tag.startsWith("studio-v"))).toBe(false);
    expect(new Set(tags).size).toBe(tags.length);
  });

  it("ignores the macOS disk image and signs the updater payloads", () => {
    expect(updaterPlatform("LiSCA_0.6.1_aarch64.dmg")).toBeNull();
    const manifest = buildUpdaterManifest({
      version: "0.6.1",
      notes: "LiSCA 0.6.1",
      pubDate: "2026-10-10T00:00:00.000Z",
      tag: "lisca-v0.6.1",
      owner: "keejkrej",
      repo: "lisca",
      files,
    });
    expect(manifest.platforms["darwin-aarch64"]).toEqual({
      signature: "mac-sig",
      url: "https://github.com/keejkrej/lisca/releases/download/lisca-v0.6.1/LiSCA_aarch64.app.tar.gz",
    });
    expect(manifest.platforms["windows-x86_64"]?.url).toContain("_x64-setup.exe");
    expect(manifest.platforms["linux-x86_64"]).toEqual({
      signature: "linux-sig",
      url: "https://github.com/keejkrej/lisca/releases/download/lisca-v0.6.1/LiSCA_0.6.1_amd64.AppImage",
    });
    expect(updaterPlatform("LiSCA_0.6.1_amd64.AppImage")).toBe("linux-x86_64");
    expect(updaterPlatform("LiSCA_0.6.1_amd64.deb")).toBeNull();
    expect(updaterPlatform("LiSCA_0.6.1_amd64.AppImage.sig")).toBeNull();
    expect(Object.keys(manifest.platforms)).toHaveLength(3);
  });

  it("uploads the same lisca-v manifest to every feed", () => {
    const manifest = buildUpdaterManifest({
      version: "0.6.1",
      notes: "LiSCA 0.6.1",
      pubDate: "2026-10-10T00:00:00.000Z",
      tag: "lisca-v0.6.1",
      owner: "keejkrej",
      repo: "lisca",
      files,
    });
    // The publication loop writes one latest.json and uploads that exact file to
    // both feeds, so every platform URL stays on the lisca-v versioned assets.
    for (const platform of Object.values(manifest.platforms)) {
      expect(platform.url).toContain("/releases/download/lisca-v0.6.1/");
      expect(platform.url).not.toContain("studio");
    }
  });

  it("rejects a macOS archive that has no architecture", () => {
    expect(() => updaterPlatform("LiSCA.app.tar.gz")).toThrow(/_aarch64/);
  });

  it("refuses two payloads for the same platform", () => {
    expect(() =>
      buildUpdaterManifest({
        version: "0.6.1",
        notes: "LiSCA 0.6.1",
        pubDate: "2026-10-10T00:00:00.000Z",
        tag: "lisca-v0.6.1",
        owner: "keejkrej",
        repo: "lisca",
        files: [...files, { name: "LiSCA_arm64.app.tar.gz", signature: "other-mac-sig" }],
      }),
    ).toThrow(/darwin-aarch64/);
  });

  it("refuses a manifest that is missing a platform", () => {
    expect(() =>
      buildUpdaterManifest({
        version: "0.6.1",
        notes: "LiSCA 0.6.1",
        pubDate: "2026-10-10T00:00:00.000Z",
        tag: "lisca-v0.6.1",
        owner: "keejkrej",
        repo: "lisca",
        files: files.slice(0, 2),
      }),
    ).toThrow(/windows-x86_64/);
  });

  it("turns updater artifacts on only for a release build", () => {
    expect(tauriUpdaterBuildConfig(true)).toEqual({
      bundle: {
        createUpdaterArtifacts: true,
        targets: ["app", "dmg", "nsis", "appimage"],
      },
    });
    expect(tauriUpdaterBuildConfig(false)).toEqual({
      plugins: { updater: { endpoints: [] } },
    });
  });
});

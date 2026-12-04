import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vite-plus/test";

const releases = [
  {
    tag_name: "notebooks-v0.1.4",
    draft: false,
    prerelease: false,
    assets: [{ name: "lisca-notebooks.zip", browser_download_url: "https://example.invalid/zip" }],
  },
  {
    tag_name: "lisca-update",
    draft: false,
    prerelease: false,
    assets: [],
  },
  {
    tag_name: "lisca-v0.6.1",
    draft: false,
    prerelease: false,
    assets: [
      {
        name: "LiSCA_0.6.1_amd64.deb",
        browser_download_url: "https://example.invalid/deb",
      },
      {
        name: "LiSCA_0.6.1_amd64.AppImage",
        browser_download_url: "https://example.invalid/appimage",
      },
      {
        name: "LiSCA_0.6.1_amd64.AppImage.sig",
        browser_download_url: "https://example.invalid/sig",
      },
      {
        name: "LiSCA_0.6.1_amd64.AppImage.zsync",
        browser_download_url: "https://example.invalid/zsync",
      },
      {
        name: "LiSCA_0.6.1_aarch64.dmg",
        browser_download_url: "https://example.invalid/dmg",
      },
      {
        name: "LiSCA_0.6.1_x64-setup.exe",
        browser_download_url: "https://example.invalid/exe",
      },
    ],
  },
  {
    tag_name: "lisca-v0.6.0",
    draft: false,
    prerelease: false,
    assets: [
      {
        name: "LiSCA_0.6.0_amd64.AppImage",
        browser_download_url: "https://example.invalid/old",
      },
    ],
  },
];

function printUrl(script: string, os: string, arch: string): string {
  const dir = mkdtempSync(join(tmpdir(), "lisca-get-lisca-"));
  const payload = join(dir, "releases.json");
  writeFileSync(payload, JSON.stringify(releases));
  const result = spawnSync("bash", [script, "--print-url"], {
    encoding: "utf8",
    env: {
      ...process.env,
      LISCA_RELEASES_JSON: payload,
      LISCA_OS: os,
      LISCA_ARCH: arch,
    },
  });
  if (result.status !== 0) {
    throw new Error(result.stderr || result.stdout || `${script} failed`);
  }
  return result.stdout.trim();
}

describe("get-lisca installer", () => {
  const script = join(import.meta.dirname, "get-lisca.sh");

  it("picks the AppImage from the newest lisca release and ignores the deb", () => {
    expect(printUrl(script, "linux", "x86_64")).toBe("https://example.invalid/appimage");
  });

  it("picks the macOS disk image and the Windows installer", () => {
    expect(printUrl(script, "darwin", "aarch64")).toBe("https://example.invalid/dmg");
    expect(printUrl(script, "windows", "x86_64")).toBe("https://example.invalid/exe");
  });

  it("ignores the lisca-update feed and notebook releases", () => {
    expect(printUrl(script, "linux", "x86_64")).not.toContain("zip");
    expect(printUrl(script, "linux", "x86_64")).not.toContain("lisca-update");
  });

  it("fails when the release has no installer for the machine", () => {
    expect(() => printUrl(script, "windows", "aarch64")).toThrow(/lisca-v0\.6\.1/);
  });
});

import { describe, expect, it } from "vite-plus/test";
import {
  assertReleaseVersions,
  desktopReleaseVersions,
  parseReleaseTag,
  versionFromReleaseTag,
} from "./check-release-version.ts";

describe("desktop release versions", () => {
  it("parses stable and prerelease tags", () => {
    expect(versionFromReleaseTag("lisca-v0.6.1")).toBe("0.6.1");
    expect(versionFromReleaseTag("lisca-v1.0.0-rc.1+build.8")).toBe("1.0.0-rc.1+build.8");
    expect(() => versionFromReleaseTag("0.6.1")).toThrow(/valid SemVer/);
    expect(() => versionFromReleaseTag("v0.6.1")).toThrow(/lisca-vX\.Y\.Z/);
    expect(() => versionFromReleaseTag("v1.0.0-01")).toThrow(/valid SemVer/);
    expect(() => versionFromReleaseTag("notebooks-v0.1.4")).toThrow(/notebooks-vX\.Y\.Z/);
    expect(parseReleaseTag("lisca-v0.6.1")).toEqual({ product: "lisca", version: "0.6.1" });
  });

  it("reports every mismatched release-bearing manifest", () => {
    expect(() =>
      assertReleaseVersions("lisca-v0.6.1", [
        { path: "desktop/package.json", version: "0.6.1" },
        { path: "desktop/product.json", version: "0.2.0" },
      ]),
    ).toThrow(/desktop\/product\.json: 0\.2\.0/);
  });

  it("keeps the shipped LiSCA desktop product on the release train", () => {
    const entries = desktopReleaseVersions(process.cwd());
    expect(entries).toHaveLength(2);
    expect(entries.map((entry) => entry.path)).toEqual([
      expect.stringContaining("package.json"),
      expect.stringContaining("product.json"),
    ]);
    const version = entries[0].version;
    expect(assertReleaseVersions(`lisca-v${version}`, entries)).toBe(version);
  });
});

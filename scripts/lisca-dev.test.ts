import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vite-plus/test";

import {
  FULLSTACK_PORTS,
  fullstackUrl,
  nativeArtifactPath,
  needsNativeBuild,
  parseDevArgs,
} from "./dev.ts";
import { parseServeArgs } from "./serve.ts";

const root = path.resolve(import.meta.dirname, "..");

describe("fullstack dev ports", () => {
  it("uses one loopback port per workflow", () => {
    expect(FULLSTACK_PORTS).toEqual({ lisca: 18767, mock: 18777 });
    expect(new Set(Object.values(FULLSTACK_PORTS)).size).toBe(2);
  });

  it("builds the fixture URL on the same fullstack route", () => {
    expect(fullstackUrl(18777)).toBe("http://127.0.0.1:18777/assay");
    expect(fullstackUrl(18777, "/tmp/run")).toBe(
      "http://127.0.0.1:18777/assay?workspace=%2Ftmp%2Frun",
    );
  });

  it("parses the workspace, port, open, and native-build switches", () => {
    expect(parseDevArgs([])).toEqual({
      port: 18767,
      workspace: undefined,
      open: false,
      build: true,
    });
    expect(parseDevArgs(["--port", "18867", "--workspace", "run", "--open", "--no-build"])).toEqual(
      {
        port: 18867,
        workspace: path.resolve("run"),
        open: true,
        build: false,
      },
    );
    expect(() => parseDevArgs(["--port", "0"])).toThrow(/--port/);
    expect(() => parseDevArgs(["--unknown"])).toThrow(/Unknown argument/);
  });

  it("parses the serve port and rejects host binding", () => {
    expect(parseServeArgs([])).toEqual({ port: 18767 });
    expect(parseServeArgs(["--port=18867"])).toEqual({ port: 18867 });
    expect(() => parseServeArgs(["--host=0.0.0.0"])).toThrow(/Unknown argument/);
  });
});

describe("native addon artifact", () => {
  it("uses the loader's platform-arch name", () => {
    expect(nativeArtifactPath("/repo", "linux", "x64")).toBe(
      path.resolve("/repo", "packages", "native", "lisca_napi.linux-x64.node"),
    );
    expect(nativeArtifactPath("/repo", "darwin", "arm64")).toBe(
      path.resolve("/repo", "packages", "native", "lisca_napi.darwin-arm64.node"),
    );
  });

  it("builds only when the matching artifact is missing", () => {
    expect(needsNativeBuild("/repo", () => false, "linux", "x64")).toBe(true);
    expect(needsNativeBuild("/repo", () => true, "linux", "x64")).toBe(false);
  });
});

describe("Docker listener", () => {
  const nginx = readFileSync(path.resolve(root, "docker/nginx.conf.template"), "utf8");

  it("forwards only the root workflow to the loopback Bun host", () => {
    expect(nginx).toContain("proxy_pass http://127.0.0.1:${FULLSTACK_PORT};");
    expect([...nginx.matchAll(/location\s+([^\s{]+)/g)].map((match) => match[1])).toEqual(["/"]);
    for (const retired of ["/app", "/align", "/annotate", "/tasks", "/profile", "/memory", "/fs"]) {
      expect(nginx).not.toMatch(new RegExp(`location\\s+${retired}[\\s/{]`));
    }
  });
});

describe("kill-tcp-listener", () => {
  it("exits cleanly when no port argument is provided", async () => {
    const { execFileSync } = await import("node:child_process");
    const script = path.resolve(root, "scripts/kill-tcp-listener.cjs");
    expect(() => execFileSync("node", [script], { stdio: "ignore" })).not.toThrow();
  });
});

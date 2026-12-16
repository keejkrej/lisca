import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { Effect } from "effect";

import {
  authorizeExistingPath,
  makeFsRootPolicy,
  resolveWorkspaceFile,
} from "../src/fullstack/fs-policy";
import {
  layerNativeApi,
  layerNativeApiWith,
  type NativeBinding,
} from "../src/fullstack/native-api";
import { makeHandler } from "../src/fullstack/server";
import { fakeFullstackApi, sampleAssayDocument } from "./support";

type Handler = (request: Request) => Promise<Response>;

const buildHandler = async (
  apiLayer: Parameters<typeof makeHandler>[0],
  options?: Parameters<typeof makeHandler>[1],
): Promise<{ readonly fetch: Handler; readonly dispose: () => Promise<void> }> => {
  const { handler, dispose } = await Effect.runPromise(makeHandler(apiLayer, options));
  return { fetch: (request) => handler(request), dispose };
};

const fileUrl = (workspace: string, path: string): string => {
  const url = new URL("http://localhost/api/files");
  url.searchParams.set("workspace", workspace);
  url.searchParams.set("path", path);
  return url.toString();
};

const dummyBinding = (): NativeBinding => ({
  openWorkspace: async (workspacePath: string) => ({
    version: 1,
    path: workspacePath,
    stage: "assay",
    bboxPositions: [],
    roiPositions: [],
    roiCount: 0,
    hasAnnotations: false,
    hasAnalysis: false,
  }),
  loadFrame: async () => ({
    width: 1,
    height: 1,
    contrast: { min: 0, max: 1 },
    pixels: new Uint16Array([1]),
  }),
});

const recordingBinding = () => {
  const saves: Array<{ readonly workspacePath: string; readonly json: string }> = [];
  const starts: Array<{ readonly workspacePath: string; readonly requestId: string }> = [];
  const binding: NativeBinding = {
    ...dummyBinding(),
    saveAssay: async (input) => {
      saves.push(input);
      return { version: 1, path: `${input.workspacePath}/assay.json` };
    },
    startAnalysis: async (input) => {
      starts.push(input);
      return {
        requestId: input.requestId,
        status: "queued",
        stage: "queued",
        progress: 0,
        message: "",
        error: null,
      };
    },
  };
  return { binding, saves, starts };
};

const assayWithSource = (
  workspace: string,
  data:
    | { readonly type: "folder"; readonly path: string }
    | { readonly type: "nd2" | "czi"; readonly path: string },
) => ({
  ...sampleAssayDocument,
  data:
    data.type === "folder"
      ? { type: "folder" as const, path: data.path, template: sampleAssayDocument.data.template }
      : { type: data.type, path: data.path },
  workspace: { path: workspace },
});

describe("workspace file route containment", () => {
  let root: string;
  let workspace: string;
  let outside: string;
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), "lisca-fs-roots-"));
    workspace = join(root, "workspace");
    outside = mkdtempSync(join(tmpdir(), "lisca-fs-secret-"));
    mkdirSync(join(workspace, "results"), { recursive: true });
    mkdirSync(join(workspace, "données"), { recursive: true });
    writeFileSync(join(workspace, "results", "traces.csv"), "a,b\n1,2\n");
    writeFileSync(join(workspace, "target.txt"), "inside");
    writeFileSync(join(workspace, "..notes.txt"), "dotdot-name");
    writeFileSync(join(workspace, "données", "δ.txt"), "unicode");
    writeFileSync(join(root, "other-root.txt"), "OTHER-ROOT");
    writeFileSync(join(outside, "secret.txt"), "TOP-SECRET");
    symlinkSync(join(outside, "secret.txt"), join(workspace, "escape.txt"));
    symlinkSync(join(workspace, "target.txt"), join(workspace, "alias.txt"));
    server = await buildHandler(fakeFullstackApi().layer, { fsRoots: [root] });
  });

  afterAll(async () => {
    await server.dispose();
    rmSync(root, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  });

  it("rejects workspace=/etc for the exact hosts repro instead of returning the file", async () => {
    const response = await server.fetch(new Request(fileUrl("/etc", "hosts")));
    expect(response.status).toBe(403);
    const body = await response.text();
    expect(body).toContain("FileUnreadable");
    expect(body).not.toContain("localhost");
  });

  it("rejects a workspace outside the configured roots", async () => {
    const response = await server.fetch(new Request(fileUrl(outside, "secret.txt")));
    expect(response.status).toBe(403);
    expect(await response.text()).not.toContain("TOP-SECRET");
  });

  it("rejects a symlink that escapes the workspace", async () => {
    const response = await server.fetch(new Request(fileUrl(workspace, "escape.txt")));
    expect(response.status).toBe(403);
    expect(await response.text()).not.toContain("TOP-SECRET");

    const absolute = await server.fetch(
      new Request(fileUrl(workspace, join(workspace, "escape.txt"))),
    );
    expect(absolute.status).toBe(403);
    expect(await absolute.text()).not.toContain("TOP-SECRET");
  });

  it("allows a nested result inside the workspace", async () => {
    const response = await server.fetch(new Request(fileUrl(workspace, "results/traces.csv")));
    expect(response.status).toBe(200);
    expect(await response.text()).toContain("a,b");
  });

  it("allows an absolute result path that resolves inside the named workspace", async () => {
    const response = await server.fetch(
      new Request(fileUrl(workspace, join(workspace, "results", "traces.csv"))),
    );
    expect(response.status).toBe(200);
    expect(await response.text()).toContain("a,b");
  });

  it("rejects an absolute path that leaves the named workspace even inside a root", async () => {
    const response = await server.fetch(
      new Request(fileUrl(workspace, join(root, "other-root.txt"))),
    );
    expect(response.status).toBe(403);
    expect(await response.text()).not.toContain("OTHER-ROOT");
  });

  it("follows a legitimate symlink whose target stays inside the workspace", async () => {
    const response = await server.fetch(new Request(fileUrl(workspace, "alias.txt")));
    expect(response.status).toBe(200);
    expect(await response.text()).toBe("inside");
  });

  it("serves unicode names without losing containment", async () => {
    const response = await server.fetch(new Request(fileUrl(workspace, "données/δ.txt")));
    expect(response.status).toBe(200);
    expect(await response.text()).toBe("unicode");
  });

  it("allows a file whose name starts with two dots but stays in the workspace", async () => {
    const response = await server.fetch(new Request(fileUrl(workspace, "..notes.txt")));
    expect(response.status).toBe(200);
    expect(await response.text()).toBe("dotdot-name");
  });

  it("rejects lexical traversal before touching the filesystem", async () => {
    for (const path of ["../secret.txt", "../etc/passwd", "/etc/hosts"]) {
      const response = await server.fetch(new Request(fileUrl(workspace, path)));
      expect(response.status).toBe(403);
    }
  });

  it("answers a missing in-workspace file with a plain 404", async () => {
    const response = await server.fetch(new Request(fileUrl(workspace, "missing.csv")));
    expect(response.status).toBe(404);
    expect(await response.text()).toContain("does not exist");
  });

  it("does not become an existence oracle for missing paths outside the roots", async () => {
    const response = await server.fetch(new Request(fileUrl("/etc/lisca-does-not-exist", "x")));
    expect(response.status).toBe(403);
  });

  it("denies /etc under the default development policy too", async () => {
    const policy = makeFsRootPolicy({ env: {} });
    expect((await authorizeExistingPath(policy, "/etc")).kind).toBe("denied");
    const resolution = await resolveWorkspaceFile(policy, "/etc", "hosts");
    expect(resolution.kind).toBe("denied");

    const defaultServer = await buildHandler(fakeFullstackApi().layer);
    try {
      const response = await defaultServer.fetch(new Request(fileUrl("/etc", "hosts")));
      expect(response.status).toBe(403);
      expect(await response.text()).not.toContain("localhost");
    } finally {
      await defaultServer.dispose();
    }
  });
});

describe("workspace, source, and native write paths use the same roots", () => {
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    server = await buildHandler(layerNativeApi);
  });

  afterAll(async () => {
    await server.dispose();
  });

  const expectDenied = (body: unknown, tag: string): void => {
    expect((body as { readonly _tag: string })._tag).toBe(tag);
    const message = (body as { readonly message: string }).message;
    expect(message).toContain("access_denied");
    expect(message).not.toContain("/etc");
  };

  it("rejects /etc through the workspace route", async () => {
    const response = await server.fetch(
      new Request(`http://localhost/api/workspace?workspace=${encodeURIComponent("/etc")}`),
    );
    expect(response.status).toBe(422);
    expectDenied(await response.json(), "WorkspaceUnreadable");

    const missing = await server.fetch(
      new Request(
        `http://localhost/api/workspace?workspace=${encodeURIComponent("/etc/lisca-nope")}`,
      ),
    );
    expect(missing.status).toBe(422);
    expectDenied(await missing.json(), "WorkspaceUnreadable");
  });

  it("rejects /etc through source and frame inspection", async () => {
    const source = await server.fetch(
      new Request(`http://localhost/api/source?kind=folder&path=${encodeURIComponent("/etc")}`),
    );
    expect(source.status).toBe(422);
    expectDenied(await source.json(), "SourceUnreadable");

    const frame = await server.fetch(
      new Request(
        `http://localhost/api/frame?kind=folder&path=${encodeURIComponent("/etc")}&pos=0&channel=0&time=0&z=0`,
      ),
    );
    expect(frame.status).toBe(422);
    expectDenied(await frame.json(), "FrameUnreadable");
  });

  it("rejects an alternate workspace in an assay save body", async () => {
    const response = await server.fetch(
      new Request("http://localhost/api/assay", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: "/etc", json: "{}" }),
      }),
    );
    expect(response.status).toBe(422);
    expectDenied(await response.json(), "AssaySaveRejected");
  });

  it("rejects writes outside the roots through host/create", async () => {
    const response = await server.fetch(
      new Request("http://localhost/api/host/create", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ parentPath: "/etc", name: "lisca-escape" }),
      }),
    );
    expect(response.status).toBe(422);
    expectDenied(await response.json(), "HostUnavailable");
  });

  it("rejects crop and annotate bodies whose workspace is outside the roots", async () => {
    const crop = await server.fetch(
      new Request("http://localhost/api/crop/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: "/etc",
          source: { kind: "folder", path: "/etc" },
          positions: [0],
          requestId: "escape",
          overwrite: false,
        }),
      }),
    );
    expect(crop.status).toBe(422);
    expectDenied(await crop.json(), "CropUnavailable");

    const annotate = await server.fetch(
      new Request(`http://localhost/api/annotate/scan?workspace=${encodeURIComponent("/etc")}`),
    );
    expect(annotate.status).toBe(422);
    expectDenied(await annotate.json(), "AnnotateUnavailable");
  });
});

describe("persisted assay source policy", () => {
  let root: string;
  let workspace: string;
  let relocated: string;
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), "lisca-assay-source-"));
    workspace = join(root, "workspace");
    relocated = join(root, "relocated-source");
    mkdirSync(workspace, { recursive: true });
    mkdirSync(relocated, { recursive: true });
    server = await buildHandler(layerNativeApi);
  });

  afterAll(async () => {
    await server.dispose();
    rmSync(root, { recursive: true, force: true });
  });

  it("rejects native analysis when the persisted assay source is outside the roots", async () => {
    writeFileSync(
      join(workspace, "assay.json"),
      JSON.stringify(assayWithSource(workspace, { type: "folder", path: "/etc" })),
    );
    const response = await server.fetch(
      new Request("http://localhost/api/analysis/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: workspace, requestId: "persisted-outside" }),
      }),
    );
    expect(response.status).toBe(422);
    const body = (await response.json()) as { readonly _tag: string; readonly message: string };
    expect(body._tag).toBe("AnalysisUnavailable");
    expect(body.message).toContain("access_denied");
    expect(body.message).not.toContain("/etc");
  });

  it("rejects crop planning when the persisted assay source is outside the roots", async () => {
    mkdirSync(join(workspace, "source"), { recursive: true });
    writeFileSync(
      join(workspace, "assay.json"),
      JSON.stringify(assayWithSource(workspace, { type: "folder", path: "/etc" })),
    );
    const response = await server.fetch(
      new Request("http://localhost/api/crop/inspect", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          source: { kind: "folder", path: join(workspace, "source") },
          pos: 0,
        }),
      }),
    );
    expect(response.status).toBe(422);
    const body = (await response.json()) as { readonly _tag: string; readonly message: string };
    expect(body._tag).toBe("CropUnavailable");
    expect(body.message).toContain("access_denied");
  });

  it("rejects direct assay saves for folder, nd2, and czi sources outside the roots", async () => {
    const recording = recordingBinding();
    const saveServer = await buildHandler(
      layerNativeApiWith(recording.binding, makeFsRootPolicy({ roots: [root] })),
    );
    try {
      for (const data of [
        { type: "folder" as const, path: "/etc" },
        { type: "nd2" as const, path: "/etc/hosts" },
        { type: "czi" as const, path: "/etc/hosts" },
      ]) {
        const response = await saveServer.fetch(
          new Request("http://localhost/api/assay", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({
              workspacePath: workspace,
              json: JSON.stringify(assayWithSource(workspace, data)),
            }),
          }),
        );
        expect(response.status).toBe(422);
        const body = (await response.json()) as {
          readonly _tag: string;
          readonly message: string;
        };
        expect(body._tag).toBe("AssaySaveRejected");
        expect(body.message).toContain("access_denied");
        expect(body.message).not.toContain("/etc");
      }
      expect(recording.saves).toHaveLength(0);
    } finally {
      await saveServer.dispose();
    }
  });

  it("allows a relocated source inside the roots on save and analysis start", async () => {
    const recording = recordingBinding();
    const saveServer = await buildHandler(
      layerNativeApiWith(recording.binding, makeFsRootPolicy({ roots: [root] })),
    );
    try {
      const document = assayWithSource(workspace, { type: "folder", path: relocated });
      const saved = await saveServer.fetch(
        new Request("http://localhost/api/assay", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ workspacePath: workspace, json: JSON.stringify(document) }),
        }),
      );
      expect(saved.status).toBe(200);
      expect(recording.saves).toHaveLength(1);

      writeFileSync(join(workspace, "assay.json"), JSON.stringify(document));
      const started = await saveServer.fetch(
        new Request("http://localhost/api/analysis/start", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ workspacePath: workspace, requestId: "relocated-analysis" }),
        }),
      );
      expect(started.status).toBe(200);
      expect(recording.starts).toHaveLength(1);
      expect(recording.starts[0]?.workspacePath).toBe(workspace);
    } finally {
      await saveServer.dispose();
    }
  });
});

describe("configured host directory policy", () => {
  let root: string;
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), "lisca-host-policy-"));
    server = await buildHandler(
      layerNativeApiWith(dummyBinding(), makeFsRootPolicy({ roots: [root] })),
    );
  });

  afterAll(async () => {
    await server.dispose();
    rmSync(root, { recursive: true, force: true });
  });

  it("confines host browsing to the roots", async () => {
    const denied = await server.fetch(
      new Request(`http://localhost/api/host/list?path=${encodeURIComponent("/etc")}`),
    );
    expect(denied.status).toBe(422);
    expect((await denied.json()) as { readonly message: string }).toMatchObject({
      _tag: "HostUnavailable",
    });

    const allowed = await server.fetch(
      new Request(`http://localhost/api/host/list?path=${encodeURIComponent(root)}`),
    );
    expect(allowed.status).toBe(200);

    const rootDefault = await server.fetch(new Request("http://localhost/api/host/list"));
    expect(rootDefault.status).toBe(200);
  });

  it("confines host directory creation to the roots", async () => {
    const denied = await server.fetch(
      new Request("http://localhost/api/host/create", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ parentPath: "/etc", name: "lisca-escape" }),
      }),
    );
    expect(denied.status).toBe(422);

    const allowed = await server.fetch(
      new Request("http://localhost/api/host/create", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ parentPath: root, name: "new-workspace" }),
      }),
    );
    expect(allowed.status).toBe(200);
    expect(existsSync(join(root, "new-workspace"))).toBe(true);
  });

  it("switches between configured roots without exposing their parent", async () => {
    const workspace = join(root, "workspace");
    const source = join(root, "source");
    mkdirSync(workspace);
    mkdirSync(source);
    const multiple = await buildHandler(
      layerNativeApiWith(dummyBinding(), makeFsRootPolicy({ roots: [workspace, source] })),
    );
    try {
      const start = await multiple.fetch(new Request("http://localhost/api/host/list"));
      expect(start.status).toBe(200);
      expect(await start.json()).toEqual({
        path: null,
        parent: null,
        entries: [
          { name: "workspace", path: workspace, isDirectory: true },
          { name: "source", path: source, isDirectory: true },
        ],
      });

      const readFolder = (path: string) =>
        multiple.fetch(
          new Request(`http://localhost/api/host/list?path=${encodeURIComponent(path)}`),
        );
      const listed = await readFolder(source);
      expect(listed.status).toBe(200);
      expect(await listed.json()).toMatchObject({ path: source, parent: "" });
      expect((await readFolder(root)).status).toBe(422);
    } finally {
      await multiple.dispose();
    }
  });
});

describe("container default is loopback and rooted", () => {
  const repoRoot = join(import.meta.dir, "../../..");

  it("publishes the container port on loopback only", () => {
    const compose = readFileSync(join(repoRoot, "docker-compose.yml"), "utf8");
    expect(compose).toContain('"127.0.0.1:${PUBLIC_PORT:-18767}:18767"');
    expect(compose).not.toContain("0.0.0.0:");
  });

  it("sets the container filesystem roots to the two bind mounts", () => {
    const compose = readFileSync(join(repoRoot, "docker-compose.yml"), "utf8");
    const dockerfile = readFileSync(join(repoRoot, "docker/Dockerfile"), "utf8");
    expect(compose).toContain("LISCA_FS_ROOTS: /root/workspace:/root/source");
    expect(dockerfile).toContain("LISCA_FS_ROOTS=/root/workspace:/root/source");
  });

  it("parses the path-delimiter root list", () => {
    const policy = makeFsRootPolicy({
      env: { LISCA_FS_ROOTS: ["/root/workspace", "/root/source"].join(delimiter) },
    });
    expect(policy.mode).toBe("configured");
    expect(policy.roots).toEqual([resolve("/root/workspace"), resolve("/root/source")]);
  });
});

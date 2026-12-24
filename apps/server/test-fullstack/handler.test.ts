import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect, Layer } from "effect";
import { FetchHttpClient } from "effect/http";

import {
  decodeFrame,
  FullstackApi,
  layerFullstackHttp,
  NativeUnavailable,
} from "../src/fullstack/shared";
import { makeHandler } from "../src/fullstack/server";
import {
  fakeFullstackApi,
  sampleAssayDocument,
  sampleAssayJson,
  sampleFrame,
  sampleSourceInspection,
  sampleSourcePath,
  sampleWorkspaceOverview,
  sampleWorkspacePath,
} from "./support";

type Handler = (request: Request) => Promise<Response>;

const buildHandler = async (
  api = fakeFullstackApi(),
  options?: { readonly clientScript?: string | undefined },
): Promise<{
  readonly fetch: Handler;
  readonly dispose: () => Promise<void>;
  readonly api: ReturnType<typeof fakeFullstackApi>;
}> => {
  const { handler, dispose } = await Effect.runPromise(makeHandler(api.layer, options));
  return { fetch: (request) => handler(request), dispose, api };
};

const pageUrl = (path: string, workspace?: string): string =>
  workspace === undefined
    ? `http://localhost${path}`
    : `http://localhost${path}?workspace=${encodeURIComponent(workspace)}`;

describe("native fullstack SSR page", () => {
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    server = await buildHandler(undefined, { clientScript: "console.log('hydrate');" });
  });

  afterAll(async () => {
    await server.dispose();
  });

  it("renders the Assay chooser and actions for a loaded workspace", async () => {
    const response = await server.fetch(new Request(pageUrl("/assay", sampleWorkspacePath)));
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("text/html");
    const html = await response.text();

    expect(html).toContain("Research field");
    expect(html).toContain('aria-label="Open existing assay"');
    expect(html).toContain(">New</button>");
    expect(html).not.toContain("Workspace details");
    expect(html).not.toContain('data-testid="workspace-report"');

    // Real hydration surface: the same #app container, serialized state and module client.
    expect(html).toContain('<div id="app">');
    expect(html).toContain('<script type="application/json" id="state">');
    expect(html).toContain('src="/client.js"');
    expect(html).not.toContain("/app/");
  });

  it("server-renders the Align session", async () => {
    const response = await server.fetch(new Request(pageUrl("/align", sampleWorkspacePath)));
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain("Position");
    expect(html).toContain("Auto");
    expect(html).toContain("Auto-detect");
    expect(html).not.toContain("/app/");
  });

  it("server-renders the Annotate page", async () => {
    const response = await server.fetch(new Request(pageUrl("/annotate", sampleWorkspacePath)));
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain("Save annotation");
    expect(html).toContain("Label");
    expect(html).toContain("ROI");
  });

  it("server-renders the Analysis gallery with task controls in the header", async () => {
    const response = await server.fetch(new Request(pageUrl("/analysis", sampleWorkspacePath)));
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).not.toContain("Start analysis");
    expect(html).toContain("Save PDF");
    expect(html).toContain("No plots yet");
    expect(html).toContain("Tasks");
  });

  it("server-renders the full Metadata document", async () => {
    const response = await server.fetch(new Request(pageUrl("/metadata", sampleWorkspacePath)));
    expect(response.status).toBe(200);
    const html = await response.text();

    expect(html).toContain('data-testid="metadata-editor"');
    expect(html).toContain("Demo assay");
    expect(html).toContain('name="assay-name"');
    expect(html).toContain("A");
    expect(html).toContain("B");
    expect(html).toContain("0:4,20:24");
    // The full document, not the truncated openWorkspace summary.
    expect(html).toContain(sampleSourcePath);
    expect(html).toContain("Save assay.json");
    expect(html).not.toContain("/app/");
  });

  it("serves the assay chooser and workspace actions without a workspace URL", async () => {
    const response = await server.fetch(new Request(pageUrl("/assay")));
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain("Research field");
    expect(html).toContain(">Transfection</span>");
    expect(html).toContain('aria-label="Open existing assay"');
    expect(html).toContain(">New</button>");
    expect(html).not.toContain("Add ?workspace=");
  });

  it("answers an unknown path with 404", async () => {
    const response = await server.fetch(new Request("http://localhost/elsewhere"));
    expect(response.status).toBe(404);
  });

  it("redirects the root to the assay stage", async () => {
    const response = await server.fetch(new Request("http://localhost/"));
    expect([301, 302, 303, 307, 308]).toContain(response.status);
    expect(response.headers.get("location")).toBe("/assay");
  });

  it("serves the onboarding inspect page", async () => {
    const response = await server.fetch(new Request(pageUrl("/onboarding?preview=field")));
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain('data-testid="onboarding-page"');
    expect(html).toContain("What biology are you imaging?");
    expect(html).toContain("Transfection and binding");
    expect(html).toContain("Cell killing");
    expect(html).toContain("Onboarding preview");
    expect(html).toContain("/assets/onboarding/field-lnp-delivery.webp");
  });

  it("serves allowlisted onboarding figures as webp images", async () => {
    const fieldAsset = await server.fetch(
      new Request("http://localhost/assets/onboarding/field-lnp-delivery.webp"),
    );
    expect(fieldAsset.status).toBe(200);
    expect(fieldAsset.headers.get("content-type")).toBe("image/webp");
    expect((await fieldAsset.bytes()).byteLength).toBeGreaterThan(1000);

    const missingAsset = await server.fetch(
      new Request("http://localhost/assets/onboarding/../brand/favicon.ico"),
    );
    expect(missingAsset.status).toBe(404);
  });

  it("serves the browser hydration bundle", async () => {
    const response = await server.fetch(new Request("http://localhost/client.js"));
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("text/javascript");
    expect(await response.text()).toContain("hydrate");
  });

  it("reports embedding provider health without offering configuration over HTTP", async () => {
    const url = "http://localhost/api/inference/health";
    const response = await server.fetch(new Request(url));
    expect(response.status).toBe(200);
    expect(await response.json()).toEqual({
      provider: "ollama",
      modelId: "test-model",
      dimensions: 256,
      configured: true,
    });
    const mutation = await server.fetch(new Request(url, { method: "POST" }));
    expect(mutation.status).toBe(404);
  });

  it("does not pass private addon diagnostics through the inference status response", async () => {
    const failingStatus = Layer.effect(
      FullstackApi,
      Effect.map(FullstackApi, (api) => ({
        ...api,
        readInferenceStatus: () =>
          Effect.fail(new NativeUnavailable({ reason: "Could not load /private/addon.node" })),
      })),
    ).pipe(Layer.provide(fakeFullstackApi().layer));
    const failed = await Effect.runPromise(makeHandler(failingStatus));
    try {
      const response = await failed.handler(new Request("http://localhost/api/inference/health"));
      expect(response.status).toBe(503);
      expect(await response.json()).toEqual({
        _tag: "NativeUnavailable",
        message: "The inference status could not be read.",
      });
    } finally {
      await failed.dispose();
    }
  });
});

describe("fullstack workspace, assay, source and host transport", () => {
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    server = await buildHandler();
  });

  afterAll(async () => {
    await server.dispose();
  });

  it("serves a workspace report as JSON", async () => {
    const response = await server.fetch(
      new Request(
        `http://localhost/api/workspace?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
      ),
    );
    expect(response.status).toBe(200);
    expect(await response.json()).toEqual(sampleWorkspaceOverview);
  });

  it("serves the complete assay.json document", async () => {
    const response = await server.fetch(
      new Request(
        `http://localhost/api/assay?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
      ),
    );
    expect(response.status).toBe(200);
    const body = (await response.json()) as {
      readonly valid: boolean;
      readonly json: string;
      readonly summary: { readonly name: string; readonly samples: ReadonlyArray<unknown> };
    };
    expect(body.valid).toBe(true);
    expect(body.json).toContain('"type": "transfection"');
    expect(body.summary.name).toBe("Demo assay");
    expect(body.summary.samples).toHaveLength(2);
  });

  it("saves a complete assay document through the host port", async () => {
    const next = { ...sampleAssayDocument, name: "Saved through the command" };
    const response = await server.fetch(
      new Request("http://localhost/api/assay", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: sampleWorkspacePath, json: JSON.stringify(next) }),
      }),
    );
    expect(response.status).toBe(200);
    expect(server.api.saves).toHaveLength(1);
    expect(server.api.saves[0]?.workspacePath).toBe(sampleWorkspacePath);
    expect(server.api.saves[0]?.json).toContain("Saved through the command");
  });

  it("does not fake a save when the native operation is unavailable", async () => {
    const noSave = await buildHandler(fakeFullstackApi({ save: "unavailable" }));
    try {
      const response = await noSave.fetch(
        new Request("http://localhost/api/assay", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ workspacePath: sampleWorkspacePath, json: sampleAssayJson }),
        }),
      );
      expect(response.status).toBe(503);
      const body = (await response.json()) as { readonly _tag: string };
      expect(body._tag).toBe("NativeUnavailable");
      expect(noSave.api.saves).toHaveLength(0);
    } finally {
      await noSave.dispose();
    }
  });

  it("serves source labels", async () => {
    const response = await server.fetch(
      new Request(
        `http://localhost/api/source?kind=folder&path=${encodeURIComponent(sampleSourcePath)}`,
      ),
    );
    expect(response.status).toBe(200);
    const body = (await response.json()) as {
      readonly labels: ReadonlyArray<string>;
      readonly positions: ReadonlyArray<number>;
    };
    expect(body.positions).toEqual(sampleSourceInspection.positions);
    expect(body.labels[0]).toBe("1");
    expect(body.labels.at(-1)).toBe("25");
  });

  it("lists and creates host folders", async () => {
    const listed = await server.fetch(new Request("http://localhost/api/host/list?path=%2Fdata"));
    expect(listed.status).toBe(200);
    const directory = (await listed.json()) as {
      readonly entries: ReadonlyArray<{ readonly name: string; readonly isDirectory: boolean }>;
    };
    expect(directory.entries.some((entry) => entry.name === "demo-workspace")).toBe(true);

    const created = await server.fetch(
      new Request("http://localhost/api/host/create", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ parentPath: "/data", name: "new-workspace" }),
      }),
    );
    expect(created.status).toBe(200);
    expect(server.api.created).toEqual(["/data/new-workspace"]);
  });

  it("serves a frame as raw bytes", async () => {
    const response = await server.fetch(
      new Request(
        "http://localhost/api/frame?kind=folder&path=%2Fdata%2Fframes&pos=0&channel=0&time=0&z=0",
      ),
    );
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("application/octet-stream");
    const frame = decodeFrame(sampleSourcePath, await response.arrayBuffer());
    expect(frame).toEqual(sampleFrame);
  });

  it("round-trips every product method through the browser transport layer", async () => {
    const bunServer = Bun.serve({
      port: 0,
      fetch: (request) => server.fetch(request),
    });
    const baseUrl = `http://localhost:${bunServer.port}`;
    try {
      const viaHttp = layerFullstackHttp(baseUrl).pipe(Layer.provide(FetchHttpClient.layer));
      const result = await Effect.runPromise(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          const workspace = yield* api.readWorkspace(sampleWorkspacePath);
          const assay = yield* api.readAssayDocument(sampleWorkspacePath);
          const source = yield* api.inspectSource({
            kind: "folder",
            path: sampleSourcePath,
            subfolderTemplate: "Pos{p}",
            filenameTemplate: "img_channel{c}_position{p}_time{t}_z{z}.png",
          });
          const frame = yield* api.loadFrame(
            { kind: "folder", path: sampleSourcePath },
            { pos: 0, channel: 0, time: 0, z: 0 },
          );
          return { workspace, assay, source, frame };
        }).pipe(Effect.provide(viaHttp)),
      );
      expect(result.workspace).toEqual(sampleWorkspaceOverview);
      expect(result.assay.valid).toBe(true);
      expect(result.assay.summary?.samples).toHaveLength(2);
      expect(result.source.labels).toHaveLength(25);
      expect(result.frame).toEqual(sampleFrame);
    } finally {
      bunServer.stop(true);
    }
  });

  it("maps a transport failure back to the typed product error", async () => {
    const bunServer = Bun.serve({
      port: 0,
      fetch: (request) => server.fetch(request),
    });
    const baseUrl = `http://localhost:${bunServer.port}`;
    try {
      const viaHttp = layerFullstackHttp(baseUrl).pipe(Layer.provide(FetchHttpClient.layer));
      const missing = "/data/gone";
      const failure = await Effect.runPromise(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          return yield* api.readWorkspace(missing);
        }).pipe(Effect.provide(viaHttp), Effect.flip),
      );
      expect(failure._tag).toBe("WorkspaceUnreadable");
      expect(failure.reason).toBe(`not_found: workspace ${missing} does not exist`);
    } finally {
      bunServer.stop(true);
    }
  });
});

describe("fullstack align and crop transport", () => {
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    server = await buildHandler();
  });

  afterAll(async () => {
    await server.dispose();
  });

  it("lists saved bbox positions and saves a detected grid", async () => {
    const listed = await server.fetch(
      new Request(
        `http://localhost/api/align/positions?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
      ),
    );
    expect(listed.status).toBe(200);
    expect(await listed.json()).toEqual([]);

    const detect = await server.fetch(
      new Request("http://localhost/api/align/detect", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          source: { kind: "folder", path: sampleSourcePath },
          frame: { pos: 0, channel: 0, time: 0, z: 0 },
        }),
      }),
    );
    expect(detect.status).toBe(200);
    const detected = (await detect.json()) as { readonly csv: string; readonly count: number };
    expect(detected.count).toBe(4);

    const saved = await server.fetch(
      new Request("http://localhost/api/align/save", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: sampleWorkspacePath,
          pos: 0,
          csv: detected.csv,
          overwrite: true,
          alignState: {
            grid: {
              enabled: true,
              shape: "rect",
              tx: 10,
              ty: 20,
              rotation: 0,
              spacingA: 20,
              spacingB: 20,
              patternWidth: 10,
              patternHeight: 10,
              opacity: 0.35,
            },
            excludedPatterns: [],
          },
        }),
      }),
    );
    expect(saved.status).toBe(200);
    expect(server.api.bboxSaves).toHaveLength(1);
    expect(server.api.savedBbox).toEqual([0]);
  });

  it("inspects, starts and reads crop progress", async () => {
    const inspected = await server.fetch(
      new Request("http://localhost/api/crop/inspect", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: sampleWorkspacePath,
          source: { kind: "folder", path: sampleSourcePath },
          pos: 0,
        }),
      }),
    );
    expect(inspected.status).toBe(200);
    expect(((await inspected.json()) as { readonly roiPages: number }).roiPages).toBe(1);

    const started = await server.fetch(
      new Request("http://localhost/api/crop/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: sampleWorkspacePath,
          source: { kind: "folder", path: sampleSourcePath },
          positions: [0],
          requestId: "crop-test",
          overwrite: false,
        }),
      }),
    );
    expect(started.status).toBe(200);
    expect(server.api.cropRequests).toEqual([
      { requestId: "crop-test", workspacePath: sampleWorkspacePath },
    ]);

    const progress = await server.fetch(
      new Request("http://localhost/api/crop/progress?requestId=crop-test"),
    );
    expect(progress.status).toBe(200);
    expect(((await progress.json()) as { readonly status: string }).status).toBe("completed");

    const latest = await server.fetch(
      new Request(
        `http://localhost/api/crop/latest?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
      ),
    );
    expect(latest.status).toBe(200);
  });
});

describe("fullstack analysis, tasks and file delivery", () => {
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    server = await buildHandler();
  });

  afterAll(async () => {
    await server.dispose();
  });

  it("keeps live analysis progress separate from the on-disk results request", async () => {
    const host = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch: (request) => {
        const url = new URL(request.url);
        if (url.searchParams.get("workspace") !== sampleWorkspacePath)
          return new Response(null, { status: 400 });
        return Response.json({
          requestId: url.pathname,
          status: "completed",
          stage: "completed",
          progress: 100,
          resultFiles: [],
        });
      },
    });
    try {
      const layer = layerFullstackHttp(`http://127.0.0.1:${host.port}`).pipe(
        Layer.provide(FetchHttpClient.layer),
      );
      const paths = await Effect.runPromise(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          const latest = yield* api.analysisLatest(sampleWorkspacePath);
          const results = yield* api.analysisResults(sampleWorkspacePath);
          return [latest?.requestId, results?.requestId];
        }).pipe(Effect.provide(layer)),
      );
      expect(paths).toEqual(["/api/analysis/latest", "/api/analysis/results"]);
    } finally {
      host.stop(true);
    }
  });

  it("starts analysis and serves its manifest", async () => {
    const started = await server.fetch(
      new Request("http://localhost/api/analysis/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: sampleWorkspacePath, requestId: "analysis-test" }),
      }),
    );
    expect(started.status).toBe(200);
    expect(((await started.json()) as { readonly status: string }).status).toBe("completed");

    const manifest = await server.fetch(
      new Request(
        `http://localhost/api/analysis/manifest?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
      ),
    );
    expect(manifest.status).toBe(200);
    const body = (await manifest.json()) as { readonly files: ReadonlyArray<unknown> };
    expect(body.files).toHaveLength(1);

    const tasks = await server.fetch(new Request("http://localhost/api/tasks"));
    expect(tasks.status).toBe(200);
    expect(await tasks.json()).toEqual([]);
  });

  it("serves result files only inside the workspace", async () => {
    const root = mkdtempSync(join(tmpdir(), "lisca-files-"));
    try {
      mkdirSync(join(root, "results"));
      writeFileSync(join(root, "results", "traces.csv"), "a,b\n1,2\n");
      const inside = await server.fetch(
        new Request(
          `http://localhost/api/files?workspace=${encodeURIComponent(root)}&path=results%2Ftraces.csv`,
        ),
      );
      expect(inside.status).toBe(200);
      expect(await inside.text()).toContain("a,b");

      const outside = await server.fetch(
        new Request(
          `http://localhost/api/files?workspace=${encodeURIComponent(root)}&path=..%2Fetc%2Fpasswd`,
        ),
      );
      expect(outside.status).toBe(403);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("fullstack annotate transport", () => {
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    server = await buildHandler();
  });

  afterAll(async () => {
    await server.dispose();
  });

  it("scans ROIs, loads labels and saves an annotation mask", async () => {
    const scan = await server.fetch(
      new Request(
        `http://localhost/api/annotate/scan?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
      ),
    );
    expect(scan.status).toBe(200);
    const scanBody = (await scan.json()) as { readonly positions: ReadonlyArray<unknown> };
    expect(scanBody.positions).toHaveLength(1);

    const labels = await server.fetch(
      new Request(
        `http://localhost/api/annotate/labels?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
      ),
    );
    expect(labels.status).toBe(200);
    expect(((await labels.json()) as ReadonlyArray<unknown>).length).toBeGreaterThan(0);

    const saved = await server.fetch(
      new Request("http://localhost/api/annotate/annotation", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: sampleWorkspacePath,
          frame: { pos: 1, roi: 0, channel: 0, time: 0, z: 0 },
          classificationLabelId: "label-live",
          mask: { width: 2, height: 2, base64: "AQAAAA==" },
        }),
      }),
    );
    expect(saved.status).toBe(200);
    expect(server.api.annotationSaves).toHaveLength(1);
  });

  it("rejects non-integer annotation mask dimensions and raw length mismatches", async () => {
    const post = (mask: unknown) =>
      server.fetch(
        new Request("http://localhost/api/annotate/annotation", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            workspacePath: sampleWorkspacePath,
            frame: { pos: 1, roi: 0, channel: 0, time: 0, z: 0 },
            mask,
          }),
        }),
      );

    expect((await post({ width: 2.5, height: 2, base64: "AQAAAA==" })).status).toBe(400);
    expect((await post({ width: "2", height: 2, base64: "AQAAAA==" })).status).toBe(400);
    expect((await post({ width: 2, height: 2, format: "raw", base64: "AQAA" })).status).toBe(400);
  });

  it("loads a ROI frame and annotation through the binary transport", async () => {
    const frame = await server.fetch(
      new Request(
        `http://localhost/api/annotate/frame?workspace=${encodeURIComponent(sampleWorkspacePath)}&pos=1&roi=0&channel=0&time=0&z=0`,
      ),
    );
    expect(frame.status).toBe(200);
    expect(frame.headers.get("content-type")).toContain("application/octet-stream");
    expect(decodeFrame(sampleSourcePath, await frame.arrayBuffer())).toEqual(sampleFrame);

    const annotation = await server.fetch(
      new Request(
        `http://localhost/api/annotate/annotation?workspace=${encodeURIComponent(sampleWorkspacePath)}&pos=1&roi=0&channel=0&time=0&z=0`,
      ),
    );
    expect(annotation.status).toBe(200);
    const body = (await annotation.json()) as { readonly mask: { readonly base64: string } };
    expect(body.mask.base64).toBe("AAAAAA==");
  });
});

describe("frame index validation", () => {
  const fields = ["pos", "channel", "time", "z"] as const;
  const invalid = [
    "NaN",
    "Infinity",
    "-Infinity",
    "1.5",
    "-1",
    "4294967296",
    "",
    "9007199254740992",
  ];
  let server: Awaited<ReturnType<typeof buildHandler>>;

  beforeAll(async () => {
    server = await buildHandler();
  });

  afterAll(async () => {
    await server.dispose();
  });

  for (const field of fields) {
    for (const value of invalid) {
      it(`rejects ${field}=${JSON.stringify(value)} before it reaches the port`, async () => {
        const params = new URLSearchParams({
          kind: "folder",
          path: sampleSourcePath,
          pos: "0",
          channel: "0",
          time: "0",
          z: "0",
        });
        params.set(field, value);
        const response = await server.fetch(
          new Request(`http://localhost/api/frame?${params.toString()}`),
        );
        expect(response.status).toBe(422);
        const body = (await response.json()) as { readonly _tag: string };
        expect(body._tag).toBe("FrameUnreadable");
      });
    }
  }
});

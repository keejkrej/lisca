import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { deflateSync } from "node:zlib";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect, Layer } from "effect";
import { FetchHttpClient } from "effect/http";

import {
  base64ToBytes,
  bytesToBase64,
  decodeFrame,
  FullstackApi,
  layerFullstackHttp,
} from "../src/fullstack/shared";
import { layerNativeApi } from "../src/fullstack/native-api";
import { makeHandler } from "../src/fullstack/server";
import { WEBMCP_CATALOG_PATH, type WebMcpTool } from "../src/fullstack/webmcp";

const nativeSpecifier = ["@lisca", "native"].join("/");

const native = await import(nativeSpecifier).catch(() => undefined);
const nativeAvailable =
  native !== undefined &&
  typeof (native as { openWorkspace?: unknown }).openWorkspace === "function" &&
  typeof (native as { readAssay?: unknown }).readAssay === "function" &&
  typeof (native as { saveAssay?: unknown }).saveAssay === "function";
const requireNative = process.env["LISCA_REQUIRE_NATIVE"] === "1";

if (requireNative && !nativeAvailable) {
  throw new Error(
    "LISCA_REQUIRE_NATIVE=1 but @lisca/native is not built with openWorkspace/readAssay/saveAssay. " +
      "Run `pnpm --filter @lisca/native build:native` first.",
  );
}

const crcTable = Array.from({ length: 256 }, (_, index) => {
  let value = index;
  for (let bit = 0; bit < 8; bit += 1) {
    value = value & 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1;
  }
  return value >>> 0;
});

const crc32 = (bytes: Uint8Array): number => {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc = crcTable[(crc ^ byte) & 0xff]! ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
};

const pngChunk = (type: string, data: Uint8Array): Uint8Array => {
  const typed = new TextEncoder().encode(type);
  const bytes = new Uint8Array(12 + data.byteLength);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, data.byteLength);
  bytes.set(typed, 4);
  bytes.set(data, 8);
  view.setUint32(8 + data.byteLength, crc32(bytes.subarray(4, 8 + data.byteLength)));
  return bytes;
};

const grayPng = (pixels: ReadonlyArray<number>): Uint8Array => {
  const width = 2;
  const height = 2;
  const header = new Uint8Array(13);
  const headerView = new DataView(header.buffer);
  headerView.setUint32(0, width);
  headerView.setUint32(4, height);
  header[8] = 8;
  header[9] = 0;
  const raw = new Uint8Array(height * (width + 1));
  for (let y = 0; y < height; y += 1) {
    raw[y * (width + 1)] = 0;
    for (let x = 0; x < width; x += 1) {
      raw[y * (width + 1) + 1 + x] = pixels[y * width + x]!;
    }
  }
  const chunks = [
    new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", header),
    pngChunk("IDAT", new Uint8Array(deflateSync(raw))),
    pngChunk("IEND", new Uint8Array()),
  ];
  const total = chunks.reduce((sum, chunk) => sum + chunk.byteLength, 0);
  const png = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    png.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return png;
};

const assay = (workspace: string, frames: string) => ({
  type: "transfection",
  name: "Native demo",
  data: {
    type: "folder",
    path: frames,
    template: { subfolder: "", filename: "frame.png" },
  },
  workspace: { path: workspace },
  interval: { value: 300, unit: "second" },
  samples: [
    { name: "A", positions: "0" },
    { name: "B", positions: "0" },
  ],
  analysis: { channels: { segmentation: 0, signal: [0] } },
  positionIndexVersion: 1,
});

describe.skipIf(!nativeAvailable)("native @lisca/native product integration", () => {
  let root: string;
  let workspace: string;
  let frames: string;
  let handler: (request: Request) => Promise<Response>;
  let dispose: () => Promise<void>;

  it("serves hosted WebMCP descriptors from the native addon", async () => {
    const response = await handler(new Request(`http://localhost${WEBMCP_CATALOG_PATH}`));
    expect(response.status).toBe(200);
    const tools = (await response.json()) as Array<Omit<WebMcpTool, "annotations" | "execute">>;
    expect(tools).toContainEqual({
      name: "workspace_status",
      title: "Workspace status",
      description: expect.any(String),
      inputSchema: {
        type: "object",
        properties: { workspace: { type: "string", description: expect.any(String) } },
        required: ["workspace"],
      },
    });
    const names = tools.map(({ name }) => name);
    expect(names).toContain("crop_inspect");
    expect(names).not.toContain("control_takeover");
    expect(names).not.toContain("assay_read");
    expect(names).not.toContain("align_load_state");
  });

  beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), "lisca-native-fullstack-"));
    workspace = join(root, "workspace");
    frames = join(root, "frames");
    mkdirSync(workspace, { recursive: true });
    mkdirSync(frames, { recursive: true });
    writeFileSync(join(frames, "frame.png"), grayPng([5, 10, 15, 20]));
    writeFileSync(join(workspace, "assay.json"), JSON.stringify(assay(workspace, frames)));

    const built = await Effect.runPromise(makeHandler(layerNativeApi));
    handler = (request) => built.handler(request);
    dispose = built.dispose;
  });

  afterAll(async () => {
    await dispose();
    rmSync(root, { recursive: true, force: true });
  });

  it("exposes the real assay and source operations", () => {
    const addon = native as {
      interfaceVersion: () => number;
      readAssay: unknown;
      saveAssay: unknown;
      inspectSource: unknown;
    };
    expect(addon.interfaceVersion()).toBeGreaterThanOrEqual(1);
    expect(typeof addon.readAssay).toBe("function");
    expect(typeof addon.saveAssay).toBe("function");
    expect(typeof addon.inspectSource).toBe("function");
  });

  it("keeps the workspace summary available through the API on a loaded Assay page", async () => {
    const response = await handler(
      new Request(`http://localhost/assay?workspace=${encodeURIComponent(workspace)}`),
    );
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain("Research field");
    expect(html).toContain('aria-label="Open existing assay"');
    expect(html).toContain(">New</button>");
    expect(html).not.toContain("Workspace details");
    expect(html).not.toContain('data-testid="workspace-error"');

    const report = await handler(
      new Request(`http://localhost/api/workspace?workspace=${encodeURIComponent(workspace)}`),
    );
    expect(report.status).toBe(200);
    expect(await report.json()).toMatchObject({
      workspacePath: workspace,
      assayName: "Native demo",
      assayType: "transfection",
      intervalSeconds: 300,
      samples: [
        { name: "A", positions: "0" },
        { name: "B", positions: "0" },
      ],
    });
  });

  it("server-renders the complete assay document on Metadata", async () => {
    const response = await handler(
      new Request(`http://localhost/metadata?workspace=${encodeURIComponent(workspace)}`),
    );
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain('data-testid="metadata-editor"');
    expect(html).toContain("Native demo");
    expect(html).toContain('name="assay-name"');
    expect(html).toContain("Save assay.json");
    expect(html).toContain(frames);
  });

  it("reads and saves the full assay document through the native host", async () => {
    const read = await handler(
      new Request(`http://localhost/api/assay?workspace=${encodeURIComponent(workspace)}`),
    );
    expect(read.status).toBe(200);
    const document = (await read.json()) as {
      readonly valid: boolean;
      readonly json: string;
      readonly summary: { readonly samples: ReadonlyArray<unknown> };
    };
    expect(document.valid).toBe(true);
    expect(document.summary.samples).toHaveLength(2);

    const next = { ...assay(workspace, frames), name: "Native saved" };
    const saved = await handler(
      new Request("http://localhost/api/assay", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: workspace, json: JSON.stringify(next) }),
      }),
    );
    expect(saved.status).toBe(200);
    const onDisk = JSON.parse(readFileSync(join(workspace, "assay.json"), "utf8")) as {
      readonly name: string;
    };
    expect(onDisk.name).toBe("Native saved");
  });

  it("saves and clears Align drift before running the real crop runtime", async () => {
    const grid = {
      enabled: true,
      shape: "rect",
      tx: 0,
      ty: 0,
      rotation: 0,
      spacingA: 1,
      spacingB: 1,
      patternWidth: 1,
      patternHeight: 1,
      opacity: 0.35,
    };
    const drift = {
      referenceTime: 0,
      interpolation: "linear",
      keyframes: [{ time: 0, dx: 0, dy: 0 }],
    };
    const saveAndReadDrift = async (value: typeof drift | null) => {
      const saved = await handler(
        new Request("http://localhost/api/align/save", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            workspacePath: workspace,
            pos: 0,
            csv: "roi,x,y,w,h\n0,0,0,1,1\n",
            overwrite: true,
            alignState: { grid, excludedPatterns: [], drift: value },
          }),
        }),
      );
      expect(saved.status).toBe(200);

      const state = await handler(
        new Request(
          `http://localhost/api/align/state?workspace=${encodeURIComponent(workspace)}&pos=0`,
        ),
      );
      expect(state.status).toBe(200);
      const loaded = (await state.json()) as { readonly pos: number; readonly drift?: unknown };
      expect(loaded.pos).toBe(0);
      return loaded.drift;
    };
    expect(await saveAndReadDrift(drift)).toEqual(drift);
    expect(await saveAndReadDrift(null)).toBeUndefined();

    const positions = await handler(
      new Request(
        `http://localhost/api/align/positions?workspace=${encodeURIComponent(workspace)}`,
      ),
    );
    expect(await positions.json()).toEqual([0]);

    const inspected = await handler(
      new Request("http://localhost/api/crop/inspect", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          source: {
            kind: "folder",
            path: frames,
            subfolderTemplate: "",
            filenameTemplate: "frame.png",
          },
          pos: 0,
        }),
      }),
    );
    expect(inspected.status).toBe(200);
    const facts = (await inspected.json()) as { readonly skipped: boolean };
    expect(facts.skipped).toBe(false);

    const requestId = `native-crop-${Date.now()}`;
    const started = await handler(
      new Request("http://localhost/api/crop/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          source: {
            kind: "folder",
            path: frames,
            subfolderTemplate: "",
            filenameTemplate: "frame.png",
          },
          positions: [0],
          requestId,
          overwrite: false,
        }),
      }),
    );
    expect(started.status).toBe(200);

    let status = "queued";
    for (
      let attempt = 0;
      attempt < 60 && !["completed", "error", "cancelled"].includes(status);
      attempt += 1
    ) {
      await Bun.sleep(100);
      const response = await handler(
        new Request(`http://localhost/api/crop/progress?requestId=${requestId}`),
      );
      const progress = (await response.json()) as {
        readonly status: string;
        readonly error?: string;
      };
      status = progress.status;
      if (status === "error") throw new Error(progress.error ?? "crop failed");
    }
    expect(status).toBe("completed");
  });

  it("runs the real analysis runtime to a terminal status", async () => {
    for (let attempt = 0; attempt < 40; attempt += 1) {
      const response = await handler(new Request("http://localhost/api/tasks"));
      const tasks = (await response.json()) as ReadonlyArray<{ readonly mutating: boolean }>;
      if (!tasks.some((task) => task.mutating)) break;
      await Bun.sleep(50);
    }
    const requestId = `native-analysis-${Date.now()}`;
    const started = await handler(
      new Request("http://localhost/api/analysis/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: workspace, requestId }),
      }),
    );
    expect(started.status).toBe(200);

    let status = "queued";
    let error: string | null = null;
    for (let attempt = 0; attempt < 200; attempt += 1) {
      await Bun.sleep(100);
      const response = await handler(
        new Request(`http://localhost/api/analysis/progress?requestId=${requestId}`),
      );
      const progress = (await response.json()) as {
        readonly status: string;
        readonly error?: string | null;
      };
      status = progress.status;
      error = progress.error ?? null;
      if (["completed", "error"].includes(status)) break;
    }
    console.log("ANALYSIS_TERMINAL", status, error ?? "");
    expect(["completed", "error"]).toContain(status);
    if (status === "error") {
      expect(error ?? "").toContain("analysis/transfection/segment/Pos0");
    }
  });

  it("uses the real Smart segment result or its real error without inventing a mask", async () => {
    const response = await handler(
      new Request("http://localhost/api/annotate/smart-segment", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          frame: { pos: 0, roi: 0, channel: 0, time: 0, z: 0 },
          points: [{ x: 0, y: 0, label: 1 }],
        }),
      }),
    );
    if (response.status === 200) {
      const body = (await response.json()) as {
        readonly width: number;
        readonly height: number;
        readonly base64: string;
      };
      expect(body.width).toBeGreaterThan(0);
      expect(body.height).toBeGreaterThan(0);
      expect(base64ToBytes(body.base64).length).toBe(body.width * body.height);
    } else {
      expect(response.status).toBe(422);
      const body = (await response.json()) as {
        readonly _tag: string;
        readonly message: string;
      };
      expect(body._tag).toBe("AnnotateUnavailable");
      expect(body.message.length).toBeGreaterThan(0);
    }
  });

  it("reads the shared runtime task host", async () => {
    const tasks = await handler(new Request("http://localhost/api/tasks"));
    expect(tasks.status).toBe(200);
    const taskList = (await tasks.json()) as ReadonlyArray<{
      readonly taskId: string;
      readonly status: string;
      readonly mutating: boolean;
    }>;
    expect(Array.isArray(taskList)).toBe(true);

    const completed = taskList.find((task) => !task.mutating);
    if (completed !== undefined) {
      const detail = await handler(
        new Request(
          `http://localhost/api/tasks/task?taskId=${encodeURIComponent(completed.taskId)}`,
        ),
      );
      expect(detail.status).toBe(200);
      const body = (await detail.json()) as {
        readonly task: { readonly taskId: string };
        readonly steps: ReadonlyArray<{ readonly stepId: string; readonly status: string }>;
      };
      expect(body.task.taskId).toBe(completed.taskId);
      expect(body.steps.length).toBeGreaterThan(0);
      const step = body.steps[0]!;
      const stepRead = await handler(
        new Request(`http://localhost/api/tasks/step?stepId=${encodeURIComponent(step.stepId)}`),
      );
      expect(stepRead.status).toBe(200);
    }

    const latest = await handler(
      new Request(
        `http://localhost/api/analysis/latest?workspace=${encodeURIComponent(workspace)}`,
      ),
    );
    expect(latest.status).toBe(200);
    const latestBody = (await latest.json()) as { readonly status?: string } | null;
    expect(latestBody === null || typeof latestBody.status === "string").toBe(true);
  });

  it("saves and reloads real native labels and a ROI annotation mask", async () => {
    for (let attempt = 0; attempt < 40; attempt += 1) {
      const response = await handler(new Request("http://localhost/api/tasks"));
      const tasks = (await response.json()) as ReadonlyArray<{ readonly mutating: boolean }>;
      if (!tasks.some((task) => task.mutating)) break;
      await Bun.sleep(50);
    }
    const labels = [
      { id: "label-live", name: "Live", color: "#22c55e" },
      { id: "label-dead", name: "Dead", color: "#ef4444" },
    ];
    const savedLabels = await handler(
      new Request("http://localhost/api/annotate/labels", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: workspace, labels }),
      }),
    );
    expect(savedLabels.status).toBe(200);
    expect(((await savedLabels.json()) as ReadonlyArray<unknown>).length).toBe(2);

    const scan = await handler(
      new Request(`http://localhost/api/annotate/scan?workspace=${encodeURIComponent(workspace)}`),
    );
    expect(scan.status).toBe(200);
    const scanBody = (await scan.json()) as {
      readonly positions: ReadonlyArray<{
        readonly pos: number;
        readonly rois: ReadonlyArray<{ readonly roi: number }>;
        readonly channels: ReadonlyArray<number>;
        readonly times: ReadonlyArray<number>;
        readonly zSlices: ReadonlyArray<number>;
      }>;
    };
    const position = scanBody.positions[0];
    expect(position).toBeDefined();
    const roi = position!.rois[0]!;
    const frame = {
      pos: position!.pos,
      roi: roi.roi,
      channel: position!.channels[0] ?? 0,
      time: position!.times[0] ?? 0,
      z: position!.zSlices[0] ?? 0,
    };

    const frameResponse = await handler(
      new Request(
        `http://localhost/api/annotate/frame?workspace=${encodeURIComponent(workspace)}&pos=${frame.pos}&roi=${frame.roi}&channel=${frame.channel}&time=${frame.time}&z=${frame.z}`,
      ),
    );
    if (frameResponse.status !== 200) console.log("ROIFRAME", await frameResponse.clone().text());
    expect(frameResponse.status).toBe(200);
    const loaded = decodeFrame(workspace, await frameResponse.arrayBuffer());
    const mask = new Uint8Array(loaded.width * loaded.height);
    mask.fill(1);

    const saved = await handler(
      new Request("http://localhost/api/annotate/annotation", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          frame,
          classificationLabelId: "label-live",
          mask: {
            width: loaded.width,
            height: loaded.height,
            format: "raw",
            base64: bytesToBase64(mask),
          },
        }),
      }),
    );
    if (saved.status !== 200) console.log("SAVEANNOT", await saved.clone().text());
    expect(saved.status).toBe(200);

    const read = await handler(
      new Request(
        `http://localhost/api/annotate/annotation?workspace=${encodeURIComponent(workspace)}&pos=${frame.pos}&roi=${frame.roi}&channel=${frame.channel}&time=${frame.time}&z=${frame.z}`,
      ),
    );
    expect(read.status).toBe(200);
    const body = (await read.json()) as {
      readonly annotation: { readonly classificationLabelId?: string };
      readonly mask: { readonly width: number; readonly height: number; readonly base64: string };
    };
    expect(body.annotation.classificationLabelId).toBe("label-live");
    expect(body.mask.width).toBe(loaded.width);
    expect(body.mask.height).toBe(loaded.height);

    const rejected = await handler(
      new Request("http://localhost/api/annotate/annotation", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          frame,
          mask: { width: loaded.width + 1, height: loaded.height + 1, base64: bytesToBase64(mask) },
        }),
      }),
    );
    expect(rejected.status).toBe(422);
  });

  it("inspects the source through the native core and its HTTP transport", async () => {
    const bunServer = Bun.serve({ port: 0, fetch: (request) => handler(request) });
    try {
      const viaHttp = layerFullstackHttp(`http://localhost:${bunServer.port}`).pipe(
        Layer.provide(FetchHttpClient.layer),
      );
      const source = await Effect.runPromise(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          return yield* api.inspectSource({
            kind: "folder",
            path: frames,
            subfolderTemplate: "",
            filenameTemplate: "frame.png",
          });
        }).pipe(Effect.provide(viaHttp)),
      );
      expect(source.positions.length).toBeGreaterThan(0);
      expect(source.labels).toHaveLength(source.positions.length);
    } finally {
      bunServer.stop(true);
    }
  });

  it("moves a real frame's u16 pixels through the HTTP transport", async () => {
    const bunServer = Bun.serve({ port: 0, fetch: (request) => handler(request) });
    try {
      const viaHttp = layerFullstackHttp(`http://localhost:${bunServer.port}`).pipe(
        Layer.provide(FetchHttpClient.layer),
      );
      const frame = await Effect.runPromise(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          return yield* api.loadFrame(
            {
              kind: "folder",
              path: frames,
              subfolderTemplate: "",
              filenameTemplate: "frame.png",
            },
            { pos: 0, channel: 0, time: 0, z: 0 },
          );
        }).pipe(Effect.provide(viaHttp)),
      );
      expect(frame.width).toBe(2);
      expect(frame.height).toBe(2);
      expect(Array.from(frame.pixels)).toEqual([5, 10, 15, 20]);
    } finally {
      bunServer.stop(true);
    }
  });

  it("turns a missing workspace into a typed readable page", async () => {
    const missing = join(root, "no-such-workspace");
    const response = await handler(
      new Request(`http://localhost/assay?workspace=${encodeURIComponent(missing)}`),
    );
    const html = await response.text();
    expect(html).toContain('data-testid="workspace-error"');
    expect(html).toContain("not_found");
    expect(html).toContain("does not exist");
    expect(html).not.toContain("panicked at");
    expect(html).not.toContain("RUST_BACKTRACE");
  });

  it("keeps Assay actions and a readable warning for an invalid assay.json", async () => {
    const invalid = join(root, "invalid-assay");
    mkdirSync(invalid);
    writeFileSync(join(invalid, "assay.json"), "{");
    const response = await handler(
      new Request(`http://localhost/assay?workspace=${encodeURIComponent(invalid)}`),
    );
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain('data-testid="assay-warning"');
    expect(html).toContain("assay.json is incomplete.");
    expect(html).toContain('aria-label="Open existing assay"');
    expect(html).toContain(">New</button>");
    expect(html).not.toContain("Workspace details");
  });
});

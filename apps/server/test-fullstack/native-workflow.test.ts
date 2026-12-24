import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { deflateSync } from "node:zlib";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { Effect, Layer } from "effect";
import { FetchHttpClient } from "effect/http";
import {
  FullstackApi,
  TRACE_PREVIEW_BYTES,
  layerFullstackHttp,
  type ExcludedRoisDocument,
} from "../src/fullstack/shared";

import {
  layerNativeApi,
  layerNativeApiWith,
  type NativeBinding,
} from "../src/fullstack/native-api";
import { makeFsRootPolicy } from "../src/fullstack/fs-policy";
import { makeHandler } from "../src/fullstack/server";

const nativeSpecifier = ["@lisca", "native"].join("/");
const native = await import(nativeSpecifier).catch(() => undefined);
const nativeAvailable =
  native !== undefined &&
  typeof (native as { openWorkspace?: unknown }).openWorkspace === "function" &&
  typeof (native as { startAnalysis?: unknown }).startAnalysis === "function";
const requireNative = process.env["LISCA_REQUIRE_NATIVE"] === "1";
if (requireNative && !nativeAvailable) {
  throw new Error("LISCA_REQUIRE_NATIVE=1 but @lisca/native is not built.");
}

const crcTable = Array.from({ length: 256 }, (_, index) => {
  let value = index;
  for (let bit = 0; bit < 8; bit += 1) value = value & 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1;
  return value >>> 0;
});
const crc32 = (bytes: Uint8Array): number => {
  let crc = 0xffffffff;
  for (const byte of bytes) crc = crcTable[(crc ^ byte) & 0xff]! ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
};
const chunk = (type: string, data: Uint8Array): Uint8Array => {
  const typed = new TextEncoder().encode(type);
  const bytes = new Uint8Array(12 + data.byteLength);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, data.byteLength);
  bytes.set(typed, 4);
  bytes.set(data, 8);
  view.setUint32(8 + data.byteLength, crc32(bytes.subarray(4, 8 + data.byteLength)));
  return bytes;
};
const grayPng = (width: number, height: number, pixels: Uint8Array): Uint8Array => {
  const header = new Uint8Array(13);
  const view = new DataView(header.buffer);
  view.setUint32(0, width);
  view.setUint32(4, height);
  header[8] = 8;
  header[9] = 0;
  const raw = new Uint8Array(height * (width + 1));
  for (let y = 0; y < height; y += 1) {
    raw[y * (width + 1)] = 0;
    raw.set(pixels.subarray(y * width, (y + 1) * width), y * (width + 1) + 1);
  }
  const parts = [
    new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", new Uint8Array(deflateSync(raw))),
    chunk("IEND", new Uint8Array()),
  ];
  const total = parts.reduce((sum, part) => sum + part.byteLength, 0);
  const png = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    png.set(part, offset);
    offset += part.byteLength;
  }
  return png;
};

const WIDTH = 32;
const HEIGHT = 32;
const TIMES = 6;
const POSITIONS = [1, 2];

const writeFrame = (root: string, pos: number, channel: number, time: number): void => {
  const pixels = new Uint8Array(WIDTH * HEIGHT).fill(channel === 0 ? 30 : 20);
  if (channel === 0) {
    for (let y = 8; y < 24; y += 1) {
      for (let x = 8; x < 24; x += 1) pixels[y * WIDTH + x] = 220;
    }
  } else {
    const signal = 50 + time * 30 + pos * 5;
    for (let y = 10; y < 22; y += 1) {
      for (let x = 10; x < 22; x += 1) pixels[y * WIDTH + x] = signal;
    }
  }
  const dir = join(root, "source", `Pos${pos}`);
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, `img_channel${channel}_position${pos}_time${time}_z0.png`),
    grayPng(WIDTH, HEIGHT, pixels),
  );
};

const request = (url: string, init?: RequestInit) => new Request(url, init);

describe.skipIf(!nativeAvailable)("complete controlled native crop + analysis", () => {
  let root: string;
  let workspace: string;
  let handler: (request: Request) => Promise<Response>;
  let dispose: () => Promise<void>;

  beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), "lisca-native-workflow-"));
    workspace = join(root, "workspace");
    mkdirSync(workspace, { recursive: true });
    for (const pos of POSITIONS) {
      for (const channel of [0, 1]) {
        for (let time = 0; time < TIMES; time += 1) writeFrame(workspace, pos, channel, time);
      }
    }
    writeFileSync(
      join(workspace, "assay.json"),
      JSON.stringify(
        {
          type: "transfection",
          name: "Workflow fixture",
          data: {
            type: "folder",
            path: join(workspace, "source"),
            template: {
              subfolder: "Pos{p}",
              filename: "img_channel{c}_position{p}_time{t}_z{z}.png",
            },
          },
          workspace: { path: workspace },
          interval: { value: 10, unit: "minute" },
          samples: [
            { name: "Sample A", positions: "0" },
            { name: "Sample/A", positions: "1" },
          ],
          analysis: {
            skipSegment: true,
            channels: { segmentation: 0, signal: [1] },
          },
          positionIndexVersion: 1,
        },
        null,
        2,
      ),
    );
    const built = await Effect.runPromise(makeHandler(layerNativeApi));
    handler = (incoming) => built.handler(incoming);
    dispose = built.dispose;
  });

  afterAll(async () => {
    await dispose();
    rmSync(root, { recursive: true, force: true });
  });

  it("crops and completes real analysis with generated result files", async () => {
    const grid = {
      enabled: true,
      shape: "rect",
      tx: 16,
      ty: 16,
      rotation: 0,
      spacingA: 32,
      spacingB: 32,
      patternWidth: 16,
      patternHeight: 16,
      opacity: 0.35,
    };
    for (const pos of POSITIONS) {
      const saved = await handler(
        request("http://localhost/api/align/save", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            workspacePath: workspace,
            pos,
            csv: "roi,x,y,w,h\n0,0,0,16,32\n1,16,0,16,32\n",
            overwrite: true,
            alignState: { grid, excludedPatterns: [] },
          }),
        }),
      );
      expect(saved.status).toBe(200);
    }

    const cropRequestId = `workflow-crop-${Date.now()}`;
    const started = await handler(
      request("http://localhost/api/crop/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          source: {
            kind: "folder",
            path: join(workspace, "source"),
            subfolderTemplate: "Pos{p}",
            filenameTemplate: "img_channel{c}_position{p}_time{t}_z{z}.png",
          },
          positions: POSITIONS,
          requestId: cropRequestId,
          overwrite: true,
        }),
      }),
    );
    expect(started.status).toBe(200);
    let cropStatus = "queued";
    let cropError: string | null = null;
    for (let attempt = 0; attempt < 300; attempt += 1) {
      await Bun.sleep(100);
      const response = await handler(
        request(
          `http://localhost/api/crop/progress?requestId=${encodeURIComponent(cropRequestId)}`,
        ),
      );
      const progress = (await response.json()) as {
        readonly status: string;
        readonly error?: string | null;
      };
      cropStatus = progress.status;
      cropError = progress.error ?? null;
      if (["completed", "error", "cancelled"].includes(cropStatus)) break;
    }
    if (cropStatus !== "completed") console.log("CROP_TERMINAL", cropStatus, cropError ?? "");
    expect(cropStatus).toBe("completed");
    for (let attempt = 0; attempt < 200; attempt += 1) {
      const tasks = await handler(request("http://localhost/api/tasks"));
      const list = (await tasks.json()) as ReadonlyArray<{ readonly mutating: boolean }>;
      if (!list.some((task) => task.mutating)) break;
      await Bun.sleep(50);
    }

    // Both names map to Sample_A. Save the first plot's disambiguated
    // folder, then reopen the host so the check depends on real persistence.
    const exclusions: ExcludedRoisDocument = {
      version: 1,
      excluded: [{ sample: "0_Sample_A", pos: 1, roi: 0 }],
    };
    const endpoint = "http://localhost/api/analysis/excluded-rois";
    const empty: ExcludedRoisDocument = { version: 1, excluded: [] };
    const wrongOwner: ExcludedRoisDocument = {
      version: 1,
      excluded: [{ sample: "0_Sample_A", pos: 2, roi: 0 }],
    };
    const updateExclusions = (document: ExcludedRoisDocument, expected: ExcludedRoisDocument) =>
      handler(
        request(endpoint, {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ workspacePath: workspace, document, expected }),
        }),
      );
    // No publication exists yet. The host must resolve stored indices through
    // the original source catalog, including the two colliding folder names.
    const rejected = await updateExclusions(wrongOwner, empty);
    expect(rejected.status).toBe(422);
    expect(await rejected.text()).toContain("does not belong exclusively");
    expect(existsSync(join(workspace, "analysis", "excluded-rois.json"))).toBe(false);
    const saved = await handler(
      request(endpoint, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: workspace, document: exclusions }),
      }),
    );
    expect(saved.status).toBe(200);
    await dispose();
    const reopened = await Effect.runPromise(makeHandler(layerNativeApi));
    handler = (incoming) => reopened.handler(incoming);
    dispose = reopened.dispose;
    const other = mkdtempSync(join(root, "independent-"));
    await Promise.all(
      (
        [
          [workspace, exclusions],
          [other, { version: 1, excluded: [] }],
        ] as const
      ).map(async ([path, expected]) => {
        const read = await handler(request(`${endpoint}?workspace=${encodeURIComponent(path)}`));
        expect(read.status).toBe(200);
        expect(await read.json()).toEqual(expected);
      }),
    );

    const analysisRequestId = `workflow-analysis-${Date.now()}`;
    const analysis = await handler(
      request("http://localhost/api/analysis/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: workspace, requestId: analysisRequestId }),
      }),
    );
    if (analysis.status !== 200) console.log("ANALYSIS_START_ERROR", await analysis.clone().text());
    expect(analysis.status).toBe(200);
    let status = "queued";
    let error: string | null = null;
    let stage = "";
    for (let attempt = 0; attempt < 600; attempt += 1) {
      await Bun.sleep(100);
      const response = await handler(
        request(
          `http://localhost/api/analysis/progress?requestId=${encodeURIComponent(analysisRequestId)}`,
        ),
      );
      const progress = (await response.json()) as {
        readonly status: string;
        readonly stage: string;
        readonly error?: string | null;
      };
      status = progress.status;
      stage = progress.stage;
      error = progress.error ?? null;
      if (["completed", "error"].includes(status)) break;
    }
    if (status !== "completed")
      console.log("ANALYSIS_FIXTURE_TERMINAL", status, stage, error ?? "");
    expect(status).toBe("completed");

    const traceRois = (pos: number) => {
      const [header, ...rows] = readFileSync(
        join(workspace, "analysis", `Pos${pos}`, "ch1.csv"),
        "utf8",
      )
        .trim()
        .split(/\r?\n/);
      const column = header!.split(",").indexOf("roi");
      expect(column).toBeGreaterThanOrEqual(0);
      return rows.map((row) => Number(row.split(",")[column])).toSorted();
    };
    expect(traceRois(1)).toEqual(Array(TIMES).fill(1));
    expect(traceRois(2)).toEqual([...Array(TIMES).fill(0), ...Array(TIMES).fill(1)]);
    for (const folder of ["0_Sample_A", "1_Sample_A"]) {
      expect(existsSync(join(workspace, "results", folder, "traces.png"))).toBe(true);
    }

    const manifest = await handler(
      request(`http://localhost/api/analysis/manifest?workspace=${encodeURIComponent(workspace)}`),
    );
    expect(manifest.status).toBe(200);
    const body = (await manifest.json()) as {
      readonly files: ReadonlyArray<{ readonly path: string }>;
    };
    expect(body.files.length).toBeGreaterThan(0);
    expect(
      body.files.some((file) =>
        existsSync(isAbsolute(file.path) ? file.path : join(workspace, file.path)),
      ),
    ).toBe(true);

    // The analysis page downloads a manifest path exactly as the native core
    // returned it. Real manifests publish absolute paths, and that request must
    // serve the artifact instead of being rejected before containment.
    const result = body.files.find((file) => isAbsolute(file.path) && existsSync(file.path));
    expect(result).toBeDefined();
    const downloadUrl = new URL("http://localhost/api/files");
    downloadUrl.searchParams.set("workspace", workspace);
    downloadUrl.searchParams.set("path", result!.path);
    downloadUrl.searchParams.set("run", analysisRequestId);
    const download = await handler(request(downloadUrl.toString()));
    expect(download.status).toBe(200);
    expect(download.headers.get("cache-control")).toBe("no-store");
    const downloaded = new Uint8Array(await download.arrayBuffer());
    expect(downloaded).toEqual(new Uint8Array(readFileSync(result!.path)));
    downloadUrl.searchParams.set("run", "previous-attempt");
    expect((await handler(request(downloadUrl.toString()))).status).toBe(409);

    const trace = join(workspace, "analysis", "Pos1", "ch1.csv");
    const inspected = new URL(downloadUrl);
    inspected.searchParams.set("path", trace);
    inspected.searchParams.set("inspect", "trace");
    expect((await handler(request(inspected.toString()))).status).toBe(409);
    inspected.searchParams.delete("run");
    expect((await handler(request(inspected.toString()))).status).toBe(409);
    inspected.searchParams.set("run", analysisRequestId);
    const original = readFileSync(trace);
    const preview = await handler(request(inspected.toString()));
    expect(preview.status).toBe(200);
    expect(await preview.text()).toEqual(original.toString());
    try {
      writeFileSync(trace, new Uint8Array(TRACE_PREVIEW_BYTES + 1));
      expect((await handler(request(inspected.toString()))).status).toBe(413);
      inspected.searchParams.delete("inspect");
      const full = await handler(request(inspected.toString()));
      expect(full.status).toBe(200);
      expect((await full.arrayBuffer()).byteLength).toBe(TRACE_PREVIEW_BYTES + 1);
    } finally {
      writeFileSync(trace, original);
    }

    const outsideUrl = new URL("http://localhost/api/files");
    outsideUrl.searchParams.set("workspace", workspace);
    outsideUrl.searchParams.set("path", "/etc/hosts");
    const outside = await handler(request(outsideUrl.toString()));
    expect(outside.status).toBe(403);
    expect(await outside.text()).not.toContain("localhost");

    const tasks = await handler(request("http://localhost/api/tasks"));
    const taskList = (await tasks.json()) as ReadonlyArray<{ readonly status: string }>;
    expect(taskList.some((task) => task.status === "completed")).toBe(true);
    expect(readdirSync(join(workspace, "results")).length).toBeGreaterThan(0);

    const snapshot = await handler(
      request(endpoint + "?workspace=" + encodeURIComponent(workspace)),
    );
    expect(await snapshot.json()).toEqual(exclusions);
    const invalid = await updateExclusions(wrongOwner, exclusions);
    expect(invalid.status).toBe(422);
    expect(await invalid.text()).toContain("does not belong exclusively");
    const concurrent = await updateExclusions(empty, empty);
    expect(concurrent.status).toBe(422);
    expect(await concurrent.text()).toContain("Reload");
    expect(
      JSON.parse(readFileSync(join(workspace, "analysis", "excluded-rois.json"), "utf8")),
    ).toEqual(exclusions);
    const host = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: handler });
    try {
      const http = layerFullstackHttp("http://127.0.0.1:" + host.port).pipe(
        Layer.provide(FetchHttpClient.layer),
      );
      await Effect.runPromise(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          const prior = yield* api.readExcludedRois(workspace);
          const first = yield* api.saveExcludedRois(workspace, empty, prior);
          expect(first).toEqual(empty);
          const stale = yield* api.saveExcludedRois(workspace, exclusions, prior).pipe(Effect.flip);
          expect(stale.reason).toContain("Reload");
        }).pipe(Effect.provide(http)),
      );
    } finally {
      host.stop(true);
    }
    expect(
      JSON.parse(readFileSync(join(workspace, "analysis", "excluded-rois.json"), "utf8")),
    ).toEqual(empty);
  }, 60000);
});

describe.skipIf(!nativeAvailable)("folder source symlink containment", () => {
  let root: string;
  let workspace: string;
  let outside: string;
  let source: string;
  let escapeSource: string;
  let handler: (request: Request) => Promise<Response>;
  let dispose: () => Promise<void>;

  const assayDocument = (sourcePath: string) => ({
    type: "transfection",
    name: "Symlink fixture",
    data: {
      type: "folder",
      path: sourcePath,
      template: {
        subfolder: "Pos{p}",
        filename: "img_channel{c}_position{p}_time{t}_z{z}.png",
      },
    },
    workspace: { path: workspace },
    interval: { value: 10, unit: "minute" },
    samples: [{ name: "Pos1", positions: "0" }],
    analysis: {
      skipSegment: true,
      channels: { segmentation: 0, signal: [1] },
    },
    positionIndexVersion: 1,
  });

  const request = (url: string, init?: RequestInit) => new Request(url, init);

  beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), "lisca-symlink-source-"));
    workspace = join(root, "workspace");
    outside = mkdtempSync(join(tmpdir(), "lisca-symlink-outside-"));
    source = join(workspace, "source");
    escapeSource = join(workspace, "escape-source");
    mkdirSync(workspace, { recursive: true });
    for (const channel of [0, 1]) {
      for (let time = 0; time < 3; time += 1) writeFrame(workspace, 1, channel, time);
    }

    // A legitimate symlink whose target is another frame inside the same
    // authorized source root must keep working for acquisition and crop.
    const targetFrame = join(source, "Pos1", "img_channel1_position1_time1_z0.png");
    const linkedFrame = join(source, "Pos1", "img_channel1_position1_time0_z0.png");
    rmSync(linkedFrame);
    symlinkSync(targetFrame, linkedFrame);

    // A directory symlink back to its ancestor and a deeper loop must neither
    // escape nor make policy traversal hang.
    mkdirSync(join(source, "Pos1", "nested"), { recursive: true });
    symlinkSync(join(source, "Pos1"), join(source, "Pos1", "linked"));
    symlinkSync(join(source, "Pos1"), join(source, "Pos1", "nested", "loop"));

    // A root-scanned folder whose matching file is a symlink to a PNG outside
    // every root. Native would follow it and disclose the pixels.
    mkdirSync(join(escapeSource, "Pos1"), { recursive: true });
    writeFileSync(
      join(outside, "secret.png"),
      grayPng(WIDTH, HEIGHT, new Uint8Array(WIDTH * HEIGHT).fill(240)),
    );
    symlinkSync(
      join(outside, "secret.png"),
      join(escapeSource, "Pos1", "img_channel0_position1_time0_z0.png"),
    );

    // Restrict roots to this fixture so the outside PNG is outside every root.
    // The binding is still the real final addon.
    const built = await Effect.runPromise(
      makeHandler(
        layerNativeApiWith(native as unknown as NativeBinding, makeFsRootPolicy({ roots: [root] })),
      ),
    );
    handler = (incoming) => built.handler(incoming);
    dispose = built.dispose;
  });

  afterAll(async () => {
    await dispose();
    rmSync(root, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  });

  const sourceUrl = (path: string) => {
    const url = new URL("http://localhost/api/source");
    url.searchParams.set("kind", "folder");
    url.searchParams.set("path", path);
    url.searchParams.set("subfolderTemplate", "Pos{p}");
    url.searchParams.set("filenameTemplate", "img_channel{c}_position{p}_time{t}_z{z}.png");
    return url.toString();
  };

  const frameUrl = (path: string, channel: number, time: number) => {
    const url = new URL("http://localhost/api/frame");
    url.searchParams.set("kind", "folder");
    url.searchParams.set("path", path);
    url.searchParams.set("subfolderTemplate", "Pos{p}");
    url.searchParams.set("filenameTemplate", "img_channel{c}_position{p}_time{t}_z{z}.png");
    url.searchParams.set("pos", "0");
    url.searchParams.set("channel", String(channel));
    url.searchParams.set("time", String(time));
    url.searchParams.set("z", "0");
    return url.toString();
  };

  it("rejects /source when a matching file symlinks outside the roots", async () => {
    const response = await handler(request(sourceUrl(escapeSource)));
    expect(response.status).toBe(422);
    const body = (await response.json()) as { readonly _tag: string; readonly message: string };
    expect(body._tag).toBe("SourceUnreadable");
    expect(body.message).toContain("access_denied");
    expect(body.message).not.toContain(outside);
  });

  it("allows /source with an in-root symlink and a directory symlink loop", async () => {
    const response = await handler(request(sourceUrl(source)));
    expect(response.status).toBe(200);
    const body = (await response.json()) as { readonly positions: ReadonlyArray<number> };
    expect(body.positions.length).toBeGreaterThan(0);
  });

  it("rejects /frame when the matched frame symlinks outside the roots", async () => {
    const response = await handler(request(frameUrl(escapeSource, 0, 0)));
    expect(response.status).toBe(422);
    const body = (await response.json()) as { readonly _tag: string; readonly message: string };
    expect(body._tag).toBe("FrameUnreadable");
    expect(body.message).toContain("access_denied");
    expect(body.message).not.toContain(outside);
  });

  it("reads the same pixels through an in-root frame symlink", async () => {
    const linked = await handler(request(frameUrl(source, 1, 0)));
    const target = await handler(request(frameUrl(source, 1, 1)));
    expect(linked.status).toBe(200);
    expect(target.status).toBe(200);
    expect(new Uint8Array(await linked.arrayBuffer())).toEqual(
      new Uint8Array(await target.arrayBuffer()),
    );
  });

  it("rejects crop start when a source frame symlinks outside the roots", async () => {
    const response = await handler(
      request("http://localhost/api/crop/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          source: {
            kind: "folder",
            path: escapeSource,
            subfolderTemplate: "Pos{p}",
            filenameTemplate: "img_channel{c}_position{p}_time{t}_z{z}.png",
          },
          positions: [1],
          requestId: "escape-crop",
          overwrite: false,
        }),
      }),
    );
    expect(response.status).toBe(422);
    const body = (await response.json()) as { readonly _tag: string; readonly message: string };
    expect(body._tag).toBe("CropUnavailable");
    expect(body.message).toContain("access_denied");
    expect(body.message).not.toContain(outside);
  });

  it("crops through a valid in-root symlink and rejects persisted analysis outside", async () => {
    const grid = {
      enabled: true,
      shape: "rect",
      tx: 16,
      ty: 16,
      rotation: 0,
      spacingA: 32,
      spacingB: 32,
      patternWidth: 16,
      patternHeight: 16,
      opacity: 0.35,
    };
    const saved = await handler(
      request("http://localhost/api/align/save", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          pos: 1,
          csv: "roi,x,y,w,h\n0,0,0,32,32\n",
          overwrite: true,
          alignState: { grid, excludedPatterns: [] },
        }),
      }),
    );
    expect(saved.status).toBe(200);

    const cropRequestId = `symlink-crop-${Date.now()}`;
    const started = await handler(
      request("http://localhost/api/crop/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          workspacePath: workspace,
          source: {
            kind: "folder",
            path: source,
            subfolderTemplate: "Pos{p}",
            filenameTemplate: "img_channel{c}_position{p}_time{t}_z{z}.png",
          },
          positions: [1],
          requestId: cropRequestId,
          overwrite: true,
        }),
      }),
    );
    expect(started.status).toBe(200);
    let cropStatus = "queued";
    let cropError: string | null = null;
    for (let attempt = 0; attempt < 300; attempt += 1) {
      await Bun.sleep(100);
      const response = await handler(
        request(
          `http://localhost/api/crop/progress?requestId=${encodeURIComponent(cropRequestId)}`,
        ),
      );
      const progress = (await response.json()) as {
        readonly status: string;
        readonly error?: string | null;
      };
      cropStatus = progress.status;
      cropError = progress.error ?? null;
      if (["completed", "error", "cancelled"].includes(cropStatus)) break;
    }
    if (cropStatus !== "completed")
      console.log("SYMLINK_CROP_TERMINAL", cropStatus, cropError ?? "");
    expect(cropStatus).toBe("completed");
    expect(readdirSync(join(workspace, "roi")).length).toBeGreaterThan(0);

    // Persisted assay source with the outside symlink is read from disk by the
    // runtime, so analysis start must apply the same source-tree policy.
    writeFileSync(join(workspace, "assay.json"), JSON.stringify(assayDocument(escapeSource)));
    const denied = await handler(
      request("http://localhost/api/analysis/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: workspace, requestId: "symlink-escape-analysis" }),
      }),
    );
    expect(denied.status).toBe(422);
    const deniedBody = (await denied.json()) as {
      readonly _tag: string;
      readonly message: string;
    };
    expect(deniedBody._tag).toBe("AnalysisUnavailable");
    expect(deniedBody.message).toContain("access_denied");
    expect(deniedBody.message).not.toContain(outside);
  }, 60000);

  it("completes persisted analysis through a valid in-root symlink", async () => {
    writeFileSync(join(workspace, "assay.json"), JSON.stringify(assayDocument(source)));
    const requestId = `symlink-analysis-${Date.now()}`;
    const started = await handler(
      request("http://localhost/api/analysis/start", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ workspacePath: workspace, requestId }),
      }),
    );
    expect(started.status).toBe(200);
    let status = "queued";
    let error: string | null = null;
    for (let attempt = 0; attempt < 600; attempt += 1) {
      await Bun.sleep(100);
      const response = await handler(
        request(
          `http://localhost/api/analysis/progress?requestId=${encodeURIComponent(requestId)}`,
        ),
      );
      const progress = (await response.json()) as {
        readonly status: string;
        readonly error?: string | null;
      };
      status = progress.status;
      error = progress.error ?? null;
      if (["completed", "error"].includes(status)) break;
    }
    if (status !== "completed") console.log("SYMLINK_ANALYSIS_TERMINAL", status, error ?? "");
    expect(status).toBe("completed");
  }, 60000);
});

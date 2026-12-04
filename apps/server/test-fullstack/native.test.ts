import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { deflateSync } from "node:zlib";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect, Layer } from "effect";
import { FetchHttpClient } from "effect/http";

import { makeHandler } from "../src/fullstack/server";
import { layerHttp } from "../src/fullstack/workspace/http-layer";
import { layerNative } from "../src/fullstack/workspace/native-layer";
import { WorkspaceReader } from "../src/fullstack/workspace/port";

/**
 * Real `@lisca/native` integration. These tests run only when the addon is
 * built (`pnpm --filter @lisca/native build:native`); they are never replaced by
 * a mock, and a skipped run means the addon was absent, not that the slice is
 * verified. CI sets `LISCA_REQUIRE_NATIVE=1`, so a missing addon fails instead
 * of skipping.
 */
const nativeSpecifier = ["@lisca", "native"].join("/");

const native = await import(nativeSpecifier).catch(() => undefined);
const nativeAvailable =
  native !== undefined &&
  typeof (native as { openWorkspace?: unknown }).openWorkspace === "function";
const requireNative = process.env["LISCA_REQUIRE_NATIVE"] === "1";

if (requireNative && !nativeAvailable) {
  throw new Error(
    "LISCA_REQUIRE_NATIVE=1 but @lisca/native is not built. " +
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

/** A 2×2 8-bit grayscale PNG, enough for the folder source's `image` decode. */
const grayPng = (pixels: ReadonlyArray<number>): Uint8Array => {
  const width = 2;
  const height = 2;
  const header = new Uint8Array(13);
  const headerView = new DataView(header.buffer);
  headerView.setUint32(0, width);
  headerView.setUint32(4, height);
  header[8] = 8; // bit depth
  header[9] = 0; // grayscale
  const raw = new Uint8Array(height * (width + 1));
  for (let y = 0; y < height; y += 1) {
    raw[y * (width + 1)] = 0; // no filter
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

describe.skipIf(!nativeAvailable)("native @lisca/native integration", () => {
  let root: string;
  let workspace: string;
  let handler: (request: Request) => Promise<Response>;
  let dispose: () => Promise<void>;

  beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), "lisca-native-fullstack-"));
    workspace = join(root, "workspace");
    const frames = join(root, "frames");
    mkdirSync(workspace, { recursive: true });
    mkdirSync(frames, { recursive: true });
    writeFileSync(join(frames, "frame.png"), grayPng([5, 10, 15, 20]));
    writeFileSync(
      join(workspace, "assay.json"),
      JSON.stringify({
        type: "transfection",
        name: "Native demo",
        data: {
          type: "folder",
          path: frames,
          template: { subfolder: "", filename: "frame.png" },
        },
        workspace: { path: workspace },
        interval: { value: 300, unit: "second" },
        samples: [{ name: "A", positions: "0" }],
        analysis: { channels: { segmentation: 0, signal: [0] } },
        positionIndexVersion: 1,
      }),
    );
    const built = await Effect.runPromise(makeHandler(layerNative));
    handler = (request) => built.handler(request);
    dispose = built.dispose;
  });

  afterAll(async () => {
    await dispose();
    rmSync(root, { recursive: true, force: true });
  });

  it("exposes the expected operation surface", () => {
    const addon = native as {
      interfaceVersion: () => number;
      loadFrame: unknown;
    };
    expect(addon.interfaceVersion()).toBeGreaterThanOrEqual(1);
    expect(typeof addon.loadFrame).toBe("function");
  });

  it("server-renders the summary the native core returned", async () => {
    const response = await handler(
      new Request(`http://localhost/native-fullstack?workspace=${encodeURIComponent(workspace)}`),
    );
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain(workspace);
    expect(html).toContain("Native demo");
    expect(html).toContain("transfection");
    expect(html).toContain("assay");
    expect(html).toContain("300 s");
    expect(html).toContain("A (positions 0)");
    expect(html).not.toContain('data-testid="workspace-error"');
  });

  it("turns a missing workspace into a typed readable page", async () => {
    const missing = join(root, "no-such-workspace");
    const response = await handler(
      new Request(`http://localhost/native-fullstack?workspace=${encodeURIComponent(missing)}`),
    );
    const html = await response.text();
    expect(html).toContain('data-testid="workspace-error"');
    expect(html).toContain("not_found");
    expect(html).toContain("does not exist");
    expect(html).not.toContain("panicked at");
    expect(html).not.toContain("RUST_BACKTRACE");
  });

  it("moves a real frame's u16 pixels through the HTTP transport", async () => {
    const bunServer = Bun.serve({
      port: 0,
      fetch: (request) => handler(request),
    });
    try {
      const viaHttp = layerHttp(`http://localhost:${bunServer.port}`).pipe(
        Layer.provide(FetchHttpClient.layer),
      );
      const frame = await Effect.runPromise(
        Effect.gen(function* () {
          const reader = yield* WorkspaceReader;
          return yield* reader.loadFrame(
            {
              kind: "folder",
              path: join(root, "frames"),
              subfolderTemplate: "",
              filenameTemplate: "frame.png",
            },
            { pos: 0, channel: 0, time: 0, z: 0 },
          );
        }).pipe(Effect.provide(viaHttp)),
      );
      expect(frame.width).toBe(2);
      expect(frame.height).toBe(2);
      expect(frame.pixels).toBeInstanceOf(Uint16Array);
      expect(Array.from(frame.pixels)).toEqual([5, 10, 15, 20]);
      expect(frame.contrastMax).toBe(255);
    } finally {
      bunServer.stop(true);
    }
  });
});

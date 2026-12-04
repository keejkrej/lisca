import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect } from "effect";

import { layerNativeApiWith, type NativeBinding } from "../src/fullstack/native-api";
import { FullstackApi, type SourceDescriptor } from "../src/fullstack/shared";
import { sampleAssayDocument, sampleAssayJson } from "./support";

/**
 * Adapter wiring only. The real addon is exercised by `native.test.ts`; this
 * test injects a fake binding so the readAssay/saveAssay/inspectSource
 * branches can be checked without the Rust build. It is a fake addon, never
 * evidence for the core.
 */
const makeBinding = (saves: Array<{ workspacePath: string; json: string }>): NativeBinding => ({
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
  readAssay: async (workspacePath: string) => ({
    version: 1,
    path: `${workspacePath}/assay.json`,
    valid: true,
    errors: [],
    json: sampleAssayJson,
  }),
  saveAssay: async (input: { workspacePath: string; json: string }) => {
    saves.push(input);
    return { version: 1, path: `${input.workspacePath}/assay.json`, summary: {} };
  },
  inspectSource: async (source: unknown) => ({
    version: 1,
    source: source as SourceDescriptor,
    positions: [1, 2],
    channels: [0],
    times: [0],
    zSlices: [0],
  }),
  loadFrame: async () => ({
    width: 1,
    height: 1,
    contrast: { min: 0, max: 1 },
    pixels: new Uint16Array([1]),
  }),
});

describe("native FullstackApi adapter (fake addon)", () => {
  let root: string;
  let workspace: string;
  let source: string;
  let assayJson: string;

  beforeAll(() => {
    root = mkdtempSync(join(tmpdir(), "lisca-native-adapter-"));
    workspace = join(root, "workspace");
    source = join(root, "source.nd2");
    const sourceFolder = join(root, "source-folder");
    mkdirSync(workspace, { recursive: true });
    mkdirSync(sourceFolder, { recursive: true });
    writeFileSync(source, "");
    assayJson = JSON.stringify({
      ...sampleAssayDocument,
      data: { ...sampleAssayDocument.data, path: sourceFolder },
      workspace: { path: workspace },
    });
  });

  afterAll(() => {
    rmSync(root, { recursive: true, force: true });
  });

  it("normalizes the complete assay document, not the summary", async () => {
    const document = await Effect.runPromise(
      Effect.gen(function* () {
        const api = yield* FullstackApi;
        return yield* api.readAssayDocument(workspace);
      }).pipe(Effect.provide(layerNativeApiWith(makeBinding([])))),
    );
    expect(document.valid).toBe(true);
    expect(document.summary?.name).toBe("Demo assay");
    expect(document.summary?.samples).toHaveLength(2);
    expect(document.json).toBe(sampleAssayJson);
  });

  it("passes the canonical text to saveAssay and rejects invalid text", async () => {
    const saves: Array<{ workspacePath: string; json: string }> = [];
    const layer = layerNativeApiWith(makeBinding(saves));

    const result = await Effect.runPromise(
      Effect.gen(function* () {
        const api = yield* FullstackApi;
        return yield* api.saveAssayDocument(workspace, assayJson);
      }).pipe(Effect.provide(layer)),
    );
    expect(result.path).toBe(workspace);
    expect(saves).toHaveLength(1);
    expect(saves[0]?.workspacePath).toBe(workspace);
    expect(saves[0]?.json).toBe(assayJson);

    const failure = await Effect.runPromise(
      Effect.gen(function* () {
        const api = yield* FullstackApi;
        return yield* api.saveAssayDocument(workspace, "{}");
      }).pipe(Effect.provide(layer), Effect.flip),
    );
    expect(failure._tag).toBe("AssaySaveRejected");
    expect(saves).toHaveLength(1);
  });

  it("derives display labels from the native source scan", async () => {
    const inspection = await Effect.runPromise(
      Effect.gen(function* () {
        const api = yield* FullstackApi;
        return yield* api.inspectSource({ kind: "nd2", path: source });
      }).pipe(Effect.provide(layerNativeApiWith(makeBinding([])))),
    );
    expect(inspection.positions).toEqual([1, 2]);
    expect(inspection.labels).toEqual(["1", "2"]);
  });
});

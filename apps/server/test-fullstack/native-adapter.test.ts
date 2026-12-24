import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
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

  it("distinguishes missing exclusions from unreadable or invalid data", async () => {
    const api = await Effect.runPromise(
      FullstackApi.pipe(Effect.provide(layerNativeApiWith(makeBinding([])))),
    );
    await Promise.all(
      [
        "{",
        '{"version":2,"excluded":[]}',
        '{"version":1,"excluded":[{"sample":" ","pos":0,"roi":2}]}',
        '{"version":1,"excluded":[{"sample":"A","pos":-1,"roi":2}]}',
        '{"version":1,"excluded":[{"sample":"A","pos":0,"roi":4294967296}]}',
      ].map(async (text) => {
        const isolated = mkdtempSync(join(root, "exclusions-"));
        const path = join(isolated, "analysis", "excluded-rois.json");
        const empty = { version: 1, excluded: [] } as const;
        expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(empty);
        mkdirSync(join(isolated, "analysis"));
        writeFileSync(path, text);
        const error = await Effect.runPromise(api.readExcludedRois(isolated).pipe(Effect.flip));
        expect(error).toMatchObject({ _tag: "AnalysisUnavailable" });
        expect(error.reason).toContain("excluded-rois.json");
        const rejected = await Effect.runPromise(
          api.saveExcludedRois(isolated, empty).pipe(Effect.flip),
        );
        expect(rejected).toMatchObject({ _tag: "AnalysisUnavailable" });
        expect(readFileSync(path, "utf8")).toBe(text);
      }),
    );
  });

  it("checks sample ownership from published positions and lets users remove stale records", async () => {
    const isolated = mkdtempSync(join(root, "sample-positions-"));
    const samples = { A: [1, 3], B: [2, 3] };
    writeFileSync(
      join(isolated, ".lisca-analysis-results.json"),
      JSON.stringify({
        generation: "5b14c068-6382-498d-85d5-837e91dfc2e0",
        files: [],
        samples,
      }),
    );
    const api = await Effect.runPromise(
      FullstackApi.pipe(
        Effect.provide(
          layerNativeApiWith({
            ...makeBinding([]),
            analysisLatest: () => ({ status: "completed", resultFiles: [] }),
          }),
        ),
      ),
    );
    const latest = await Effect.runPromise(api.analysisLatest(isolated));
    expect(latest?.samplePositions).toEqual(samples);
    const alias = join(root, "linked-workspace");
    symlinkSync(isolated, alias, "junction");
    const viaAlias = await Effect.runPromise(api.analysisLatest(alias + "/."));
    expect(viaAlias?.publishedWorkspace).toBe(realpathSync(isolated));
    const empty = { version: 1, excluded: [] } as const;
    await Promise.all(
      [2, 3, 4].map(async (pos) => {
        const wrong = { version: 1, excluded: [{ sample: "A", pos, roi: 3 }] } as const;
        const error = await Effect.runPromise(
          api.saveExcludedRois(isolated, wrong, empty).pipe(Effect.flip),
        );
        expect(error.reason).toContain("does not belong exclusively to");
      }),
    );
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(empty);
    const valid = { version: 1, excluded: [{ sample: "A", pos: 1, roi: 3 }] } as const;
    await Effect.runPromise(api.saveExcludedRois(isolated, valid, empty));
    const old = {
      version: 1,
      excluded: [...valid.excluded, { sample: "old", pos: 4, roi: 9 }],
    } as const;
    writeFileSync(join(isolated, "analysis", "excluded-rois.json"), JSON.stringify(old));
    await Effect.runPromise(api.saveExcludedRois(isolated, valid, old));
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(valid);
  });

  it("checks current sample owners and raw names after Metadata changes", async () => {
    const isolated = mkdtempSync(join(root, "edited-assay-"));
    writeFileSync(
      join(isolated, ".lisca-analysis-results.json"),
      JSON.stringify({
        generation: "5b14c068-6382-498d-85d5-837e91dfc2e0",
        files: [],
        samples: { A_B: [1], C: [2] },
        sample_names: { A_B: "A B", C: "C" },
      }),
    );
    const current = (name: string, moved: boolean) =>
      writeFileSync(
        join(isolated, "assay.json"),
        JSON.stringify({
          ...JSON.parse(assayJson),
          workspace: { path: isolated },
          samples: [
            { name, positions: moved ? "1" : "0" },
            { name: "C", positions: moved ? "0" : "1" },
          ],
        }),
      );
    const api = await Effect.runPromise(
      FullstackApi.pipe(Effect.provide(layerNativeApiWith(makeBinding([])))),
    );
    const initial = { version: 1, excluded: [] } as const;
    const next = { version: 1, excluded: [{ sample: "A_B", pos: 1, roi: 3 }] } as const;
    current("A B", true);
    const moved = await Effect.runPromise(
      api.saveExcludedRois(isolated, next, initial).pipe(Effect.flip),
    );
    expect(moved.reason).toContain("does not belong exclusively");
    current("A/B", false);
    const renamed = await Effect.runPromise(
      api.saveExcludedRois(isolated, next, initial).pipe(Effect.flip),
    );
    expect(renamed.reason).toContain("changed");
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(initial);
    current("A B", false);
    await Effect.runPromise(api.saveExcludedRois(isolated, next, initial));
    current("A/B", true);
    await Effect.runPromise(api.saveExcludedRois(isolated, initial, next));
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(initial);
  });

  it("rejects stale and concurrent edits without silently losing an exclusion", async () => {
    const isolated = mkdtempSync(join(root, "concurrent-exclusions-"));
    const api = await Effect.runPromise(
      FullstackApi.pipe(Effect.provide(layerNativeApiWith(makeBinding([])))),
    );
    const empty = { version: 1, excluded: [] } as const;
    const docs = [1, 2].map(
      (roi) => ({ version: 1, excluded: [{ sample: "A", pos: 0, roi }] }) as const,
    );
    const writes = await Promise.allSettled(
      docs.map((doc) => Effect.runPromise(api.saveExcludedRois(isolated, doc, empty))),
    );
    const winner = writes.findIndex((v) => v.status === "fulfilled");
    expect(writes.filter((v) => v.status === "fulfilled")).toHaveLength(1);
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(docs[winner]);
    const conflict = await Effect.runPromise(
      api.saveExcludedRois(isolated, docs[1 - winner]!, empty).pipe(Effect.flip),
    );
    expect(conflict.reason).toContain("Reload");
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(docs[winner]);
    const merged = { version: 1, excluded: docs.flatMap((doc) => doc.excluded) } as const;
    await Effect.runPromise(api.saveExcludedRois(isolated, merged, docs[winner]!));
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(merged);
    expect(readdirSync(join(isolated, "analysis"))).toEqual(["excluded-rois.json"]);
  });

  it("publishes complete exclusion changes and preserves the previous file on invalid input", async () => {
    const isolated = mkdtempSync(join(root, "save-exclusions-"));
    const api = await Effect.runPromise(
      FullstackApi.pipe(Effect.provide(layerNativeApiWith(makeBinding([])))),
    );
    const saved = { version: 1, excluded: [{ sample: "A", pos: 0, roi: 3 }] } as const;
    await Effect.runPromise(api.saveExcludedRois(isolated, saved));
    const rejected = await Effect.runPromise(
      api
        .saveExcludedRois(isolated, { version: 1, excluded: [{ sample: "A", pos: 0, roi: -1 }] })
        .pipe(Effect.flip),
    );
    expect(rejected).toMatchObject({ _tag: "AnalysisUnavailable" });
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(saved);
    const empty = { version: 1, excluded: [] } as const;
    await Effect.runPromise(api.saveExcludedRois(isolated, empty, saved));
    expect(await Effect.runPromise(api.readExcludedRois(isolated))).toEqual(empty);
    expect(readdirSync(join(isolated, "analysis"))).toEqual(["excluded-rois.json"]);
  });
});

import { Effect, Layer } from "effect";
import { parseAppAssayJson } from "@lisca/client/app-assay-json";
import { sampleRowFromDisk, sampleRowToDisk } from "@lisca/client/app/sample-positions";

import { FullstackApi } from "../api";
import {
  AssaySaveRejected,
  AssayUnreadable,
  FrameUnreadable,
  HostUnavailable,
  NativeUnavailable,
  SourceUnreadable,
  WorkspaceUnreadable,
  AlignUnreadable,
  CropUnavailable,
  type AlignGridState,
  type SavedAlignState,
  type DetectGridResult,
  type SaveBboxInput,
  type CropProgress,
  type AnalysisProgress,
  type AnnotationLabel,
  type RoiWorkspaceScan,
  type LoadedRoiAnnotation,
  type RoiFrameAnnotation,
  AnnotateUnavailable,
  type AnalysisManifest,
  type ExcludedRoisDocument,
  type TaskSummary,
  TaskUnavailable,
  type AssayDocument,
  type HostDirectory,
  type LoadedFrame,
  type SaveAssayResult,
  type SourceInspection,
  type WorkspaceOverview,
} from "../types";

export const sampleWorkspacePath = "/data/demo-workspace";
export const sampleSourcePath = "/data/frames";

export const sampleWorkspaceOverview: WorkspaceOverview = {
  workspacePath: sampleWorkspacePath,
  stage: "cropped",
  assayType: "transfection",
  assayName: "Demo assay",
  assayError: null,
  intervalSeconds: 300,
  samples: [
    {
      name: "A",
      positions: "0:4,20:24",
      segmentationChannel: 0,
      signalChannels: [1],
    },
  ],
  sourceKind: "folder",
  sourcePath: sampleSourcePath,
  alignedPositions: [0, 1, 2],
  roiPositions: [0, 1],
  roiCount: 12,
  hasAnnotations: false,
  hasAnalysis: false,
};

export const sampleAssayDocument = {
  type: "transfection",
  name: "Demo assay",
  data: {
    type: "folder",
    path: sampleSourcePath,
    template: { subfolder: "Pos{p}", filename: "img_channel{c}_position{p}_time{t}_z{z}.png" },
  },
  workspace: { path: sampleWorkspacePath },
  interval: { value: 300, unit: "second" },
  samples: [
    { name: "A", positions: "0:4,20:24" },
    { name: "B", positions: "10" },
  ],
  analysis: { channels: { segmentation: 0, signal: [1] } },
  positionIndexVersion: 1,
} as const;

export const sampleAssayJson = JSON.stringify(sampleAssayDocument, null, 2);

export const sampleSourceInspection: SourceInspection = {
  kind: "folder",
  path: sampleSourcePath,
  positions: [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
  ],
  labels: Array.from({ length: 25 }, (_, index) => String(index + 1)),
  channels: [0, 1],
  times: [0, 1],
  zSlices: [0],
};

export const sampleFrame: LoadedFrame = {
  width: 2,
  height: 2,
  contrastMin: 0,
  contrastMax: 65535,
  pixels: new Uint16Array([5, 10, 15, 20]),
};

export const assayDocumentFromJson = (workspacePath: string, json: string): AssayDocument => {
  const summary = parseAppAssayJson(json, sampleRowFromDisk, sampleRowToDisk);
  return {
    version: 1,
    path: workspacePath,
    valid: true,
    errors: [],
    json,
    summary,
  };
};

export interface FakeFullstackApi {
  readonly layer: Layer.Layer<FullstackApi>;
  readonly saves: ReadonlyArray<{ readonly workspacePath: string; readonly json: string }>;
  readonly created: ReadonlyArray<string>;
  readonly bboxSaves: ReadonlyArray<SaveBboxInput>;
  readonly cropRequests: ReadonlyArray<{
    readonly requestId: string;
    readonly workspacePath: string;
  }>;
  readonly savedBbox: ReadonlyArray<number>;
  readonly analysisRuns: ReadonlyArray<{
    readonly workspacePath: string;
    readonly requestId: string;
  }>;
  readonly annotationSaves: ReadonlyArray<{
    readonly workspacePath: string;
    readonly frame: unknown;
    readonly annotation: unknown;
  }>;
  readonly excludedRoisSaves: ReadonlyArray<ExcludedRoisDocument>;
  readonly excludedRois: () => ExcludedRoisDocument;
}

/**
 * A deterministic fake of the host port. These are unit tests: they are not
 * evidence for `@lisca/native`.
 */
export const fakeFullstackApi = (options?: {
  readonly workspacePath?: string | undefined;
  readonly assayJson?: string | undefined;
  readonly save?: "native" | "unavailable" | undefined;
  readonly frame?: LoadedFrame | undefined;
  /** Raw runtime percentage (0..=100) returned by startAnalysis. */
  readonly analysisProgress?: number | undefined;
}): FakeFullstackApi => {
  const workspacePath = options?.workspacePath ?? sampleWorkspacePath;
  const assayJson = options?.assayJson ?? sampleAssayJson;
  const frame = options?.frame ?? sampleFrame;
  const saves: Array<{ workspacePath: string; json: string }> = [];
  const created: string[] = [];
  const savedBbox: number[] = [];
  const alignStates = new Map<number, SavedAlignState>();
  const bboxSaves: SaveBboxInput[] = [];
  const cropRequests: Array<{ requestId: string; workspacePath: string }> = [];
  const cropProgressById = new Map<string, CropProgress>();
  const analysisById = new Map<string, AnalysisProgress>();
  const analysisRuns: Array<{ readonly workspacePath: string; readonly requestId: string }> = [];
  let labels: AnnotationLabel[] = [{ id: "label-live", name: "Live", color: "#22c55e" }];
  const annotationSaves: Array<{
    readonly workspacePath: string;
    readonly frame: unknown;
    readonly annotation: unknown;
  }> = [];
  let excludedRoisDoc: ExcludedRoisDocument = { version: 1, excluded: [] };
  const excludedRoisSaves: ExcludedRoisDocument[] = [];
  const tasks: TaskSummary[] = [];
  const analysisFiles = [
    { kind: "csv", fileName: "traces.csv", path: `${workspacePath}/results/traces.csv` },
  ];
  const grid: AlignGridState = {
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
  };

  const layer = Layer.succeed(
    FullstackApi,
    FullstackApi.of({
      readInferenceStatus: () =>
        Effect.succeed({
          provider: "ollama",
          modelId: "test-model",
          dimensions: 256,
          configured: true,
        }),
      readWorkspace: (path) =>
        path === workspacePath
          ? Effect.succeed({ ...sampleWorkspaceOverview, workspacePath: path })
          : Effect.fail(
              new WorkspaceUnreadable({
                workspacePath: path,
                reason: `not_found: workspace ${path} does not exist`,
              }),
            ),
      readAssayDocument: (path) =>
        path === workspacePath
          ? Effect.succeed(assayDocumentFromJson(path, assayJson))
          : Effect.fail(
              new AssayUnreadable({
                workspacePath: path,
                reason: `not_found: workspace ${path} does not exist`,
              }),
            ),
      saveAssayDocument: (path, json) => {
        if ((options?.save ?? "native") === "unavailable") {
          return Effect.fail(
            new NativeUnavailable({
              reason: "The native core does not expose save_assay yet.",
            }),
          );
        }
        try {
          const summary = parseAppAssayJson(json, sampleRowFromDisk, sampleRowToDisk);
          saves.push({ workspacePath: path, json });
          return Effect.succeed<SaveAssayResult>({ path, summary });
        } catch (cause) {
          return Effect.fail(
            new AssaySaveRejected({
              workspacePath: path,
              reason: cause instanceof Error ? cause.message : String(cause),
            }),
          );
        }
      },
      inspectSource: (source) =>
        source.path === sampleSourcePath
          ? Effect.succeed({ ...sampleSourceInspection, kind: source.kind, path: source.path })
          : Effect.fail(
              new SourceUnreadable({
                sourcePath: source.path,
                reason: `not_found: source ${source.path} does not exist`,
              }),
            ),
      listDirectory: (path): Effect.Effect<HostDirectory, HostUnavailable> =>
        path === null || path === "/data"
          ? Effect.succeed({
              path: path ?? "/data",
              parent: path === null ? null : "/",
              entries: [
                { name: "demo-workspace", path: "/data/demo-workspace", isDirectory: true },
                { name: "frames", path: "/data/frames", isDirectory: true },
              ],
            })
          : Effect.succeed({
              path,
              parent: "/data",
              entries: [{ name: "frame.nd2", path: `${path}/frame.nd2`, isDirectory: false }],
            }),
      createDirectory: (parentPath, name) => {
        const path = `${parentPath.replace(/\/+$/, "")}/${name}`;
        created.push(path);
        return Effect.succeed({ path });
      },
      listSavedBboxPositions: (workspacePath) =>
        workspacePath === workspacePath
          ? Effect.succeed([...savedBbox])
          : Effect.fail(new AlignUnreadable({ workspacePath, reason: "not_found" })),
      loadAlignState: (_workspacePath, pos) => Effect.succeed(alignStates.get(pos) ?? null),
      detectGrid: (input): Effect.Effect<DetectGridResult, AlignUnreadable> =>
        Effect.succeed({
          version: 1,
          ...grid,
          count: 4,
          islands: 4,
          confidence: 0.92,
          residualPx: 0.4,
          csv: "roi,x,y,w,h\n0,10,20,10,10\n1,30,20,10,10\n2,10,40,10,10\n3,30,40,10,10\n",
          patterns: [
            { roi: 0, i: 0, j: 0, x: 10, y: 20, w: 10, h: 10 },
            { roi: 1, i: 1, j: 0, x: 30, y: 20, w: 10, h: 10 },
            { roi: 2, i: 0, j: 1, x: 10, y: 40, w: 10, h: 10 },
            { roi: 3, i: 1, j: 1, x: 30, y: 40, w: 10, h: 10 },
          ],
        }),
      saveBbox: (input) => {
        bboxSaves.push(input);
        savedBbox.push(input.pos);
        alignStates.set(input.pos, {
          version: 1,
          workspacePath: input.workspacePath,
          pos: input.pos,
          grid: input.alignState.grid,
          excludedPatterns: [...input.alignState.excludedPatterns],
          ...(input.alignState.drift === undefined ? {} : { drift: input.alignState.drift }),
        });
        return Effect.succeed({
          version: 1,
          pos: input.pos,
          bboxPath: `bbox/Pos${input.pos}.csv`,
          alignPath: `align/Pos${input.pos}.json`,
          replacedExisting: false,
        });
      },
      inspectCropPosition: (input) =>
        input.workspacePath === workspacePath
          ? Effect.succeed({
              version: 1,
              pos: input.pos,
              roiPages: 1,
              skipped: false,
              roiExists: false,
            })
          : Effect.fail(
              new CropUnavailable({ workspacePath: input.workspacePath, reason: "not_found" }),
            ),
      startCrop: (input) => {
        cropRequests.push({ requestId: input.requestId, workspacePath: input.workspacePath });
        const progress: CropProgress = {
          completedPositions: input.positions.length,
          completedRois: input.positions.length,
          error: null,
          message: "Done",
          position: input.positions.at(-1) ?? null,
          requestId: input.requestId,
          skippedPositions: [],
          status: "completed",
          totalPositions: input.positions.length,
          totalRois: input.positions.length,
        };
        cropProgressById.set(input.requestId, progress);
        return Effect.succeed({
          disposition: "started",
          requestId: input.requestId,
          status: "queued",
        });
      },
      cropProgress: (requestId) => Effect.succeed(cropProgressById.get(requestId) ?? null),
      cropLatest: () => {
        const last = [...cropProgressById.values()].at(-1);
        return Effect.succeed(last ?? null);
      },
      cancelCrop: (requestId) => Effect.succeed(cropProgressById.get(requestId) ?? null),
      startAnalysis: (path, requestId) => {
        analysisRuns.push({ workspacePath: path, requestId });
        const progress: AnalysisProgress = {
          requestId,
          status: "completed",
          stage: "completed",
          progress: options?.analysisProgress ?? 1,
          message: "Analysis complete",
          error: null,
          resultFiles: analysisFiles,
        };
        analysisById.set(requestId, progress);
        return Effect.succeed(progress);
      },
      analysisProgress: (requestId) => Effect.succeed(analysisById.get(requestId) ?? null),
      analysisLatest: () => Effect.succeed([...analysisById.values()].at(-1) ?? null),
      analysisResults: () => Effect.succeed([...analysisById.values()].at(-1) ?? null),
      analysisManifest: () =>
        Effect.succeed({
          version: 1,
          workspacePath,
          files: analysisFiles,
        } satisfies AnalysisManifest),
      readTraceTable: () =>
        Effect.fail(new NativeUnavailable({ reason: "No trace table supplied by this fixture." })),
      readExcludedRois: () => Effect.succeed(excludedRoisDoc),
      saveExcludedRois: (_path, document) => {
        excludedRoisDoc = document;
        excludedRoisSaves.push(document);
        return Effect.succeed(document);
      },
      listTasks: () => Effect.succeed(tasks),
      task: (taskId) => Effect.fail(new TaskUnavailable({ reason: `not_found: task ${taskId}` })),
      step: (stepId) => Effect.fail(new TaskUnavailable({ reason: `not_found: step ${stepId}` })),
      cancelTask: (taskId) =>
        Effect.fail(new TaskUnavailable({ reason: `not_found: task ${taskId}` })),
      dismissTask: (taskId) =>
        Effect.fail(new TaskUnavailable({ reason: `not_found: task ${taskId}` })),
      cancelStep: (stepId) =>
        Effect.fail(new TaskUnavailable({ reason: `not_found: step ${stepId}` })),
      retryStep: (stepId) =>
        Effect.fail(new TaskUnavailable({ reason: `not_found: step ${stepId}` })),
      scanRoiWorkspace: (path) =>
        Effect.succeed({
          version: 1,
          positions: [
            {
              pos: 1,
              channels: [0],
              times: [0, 1],
              zSlices: [0],
              rois: [{ roi: 0, fileName: "roi0.tif", x: 0, y: 0, w: 2, h: 2 }],
            },
          ],
        } satisfies RoiWorkspaceScan),
      listAnnotationLabels: () => Effect.succeed(labels),
      saveAnnotationLabels: (_path, next) => {
        labels = [...next];
        return Effect.succeed(labels);
      },
      loadRoiFrame: () => Effect.succeed(sampleFrame),
      loadRoiAnnotation: () =>
        Effect.succeed({
          annotation: { classificationLabelId: null },
          mask: { width: 2, height: 2, bytes: new Uint8Array([0, 0, 0, 0]) },
        } satisfies LoadedRoiAnnotation),
      smartSegment: () =>
        Effect.fail(
          new AnnotateUnavailable({
            workspacePath: "fake",
            reason: "Smart segment model is not available in the fake host.",
          }),
        ),
      saveRoiAnnotation: (_path, frame, annotation) => {
        annotationSaves.push({ workspacePath: _path, frame, annotation });
        return Effect.succeed({
          classificationLabelId: annotation.classificationLabelId ?? null,
        } satisfies RoiFrameAnnotation);
      },
      loadFrame: (source) =>
        source.path === sampleSourcePath
          ? Effect.succeed(frame)
          : Effect.fail(
              new FrameUnreadable({
                sourcePath: source.path,
                reason: `not_found: source ${source.path} does not exist`,
              }),
            ),
    }),
  );

  return {
    layer,
    saves,
    created,
    bboxSaves,
    cropRequests,
    savedBbox,
    analysisRuns,
    annotationSaves,
    excludedRoisSaves,
    excludedRois: () => excludedRoisDoc,
  };
};

import { mkdir, readFile, readdir, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { Effect, Layer, Schema } from "effect";
import {
  assayJsonForOwnership,
  publishedOwnership,
  readExclusions,
  saveExclusions,
} from "./roi-exclusions";

import {
  assertPathAuthorized,
  authorizeExistingPath,
  assertSourcePathAuthorized,
  defaultFsRootPolicy,
  FsAccessError,
  FS_ACCESS_DENIED_REASON,
  FS_PATH_NOT_FOUND_REASON,
  type FsRootPolicy,
} from "./fs-policy";
import {
  AssaySaveRejected,
  AssayUnreadable,
  documentFromJson,
  formFromDocument,
  assaySampleOwnership,
  sampleOwnsPosition,
  sourceDescriptorFromForm,
  FrameUnreadable,
  FullstackApi,
  HostUnavailable,
  InferenceStatusSchema,
  NativeUnavailable,
  SourceUnreadable,
  WorkspaceUnreadable,
  type FrameIndex,
  type HostDirectory,
  type LoadedFrame,
  type SaveAssayResult,
  type SourceDescriptor,
  type SourceInspection,
  type WorkspaceOverview,
  type SavedAlignState,
  type DetectGridResult,
  type SaveBboxInput,
  type SaveBboxResult,
  type CropPosition,
  type CropPositionInput,
  type CropRequest,
  type CropStartResult,
  type CropProgress,
  AlignUnreadable,
  AlignSaveRejected,
  CropUnavailable,
  AnalysisUnavailable,
  TaskUnavailable,
  type AnalysisProgress,
  type AnalysisManifest,
  ExcludedRoisDocumentSchema,
  type TaskSummary,
  type TaskDetail,
  type StepDetail,
  AnnotateUnavailable,
  type RoiWorkspaceScan,
  type AnnotationLabel,
  type RoiFrameIndex,
  type LoadedRoiAnnotation,
  type RoiFrameAnnotation,
  type SmartSegmentPoint,
  type SmartSegmentResult,
} from "./shared";

export interface NativeBinding {
  readonly openWorkspace: (workspacePath: string) => unknown;
  readonly loadFrame: (source: unknown, frame: unknown) => unknown;
  readonly webMcpToolDescriptors?: (() => unknown) | undefined;
  readonly inferenceHealth?: (() => unknown) | undefined;
  readonly readAssay?: ((workspacePath: string) => unknown) | undefined;
  readonly saveAssay?:
    | ((input: { readonly workspacePath: string; readonly json: string }) => unknown)
    | undefined;
  readonly inspectSource?: ((source: unknown) => unknown) | undefined;
  readonly listSavedBboxPositions?: ((workspacePath: string) => unknown) | undefined;
  readonly loadAlignState?: ((workspacePath: string, pos: number) => unknown) | undefined;
  readonly detectGrid?: ((input: unknown) => unknown) | undefined;
  readonly saveBbox?: ((input: unknown) => unknown) | undefined;
  readonly inspectCropPosition?: ((input: unknown) => unknown) | undefined;
  readonly startCrop?: ((input: unknown) => unknown) | undefined;
  readonly cropProgress?: ((requestId: string) => unknown) | undefined;
  readonly cropLatest?: ((workspacePath: string) => unknown) | undefined;
  readonly cancelCrop?: ((requestId: string) => unknown) | undefined;
  readonly startAnalysis?:
    | ((input: { readonly workspacePath: string; readonly requestId: string }) => unknown)
    | undefined;
  readonly analysisProgress?: ((requestId: string) => unknown) | undefined;
  readonly analysisLatest?: ((workspacePath: string) => unknown) | undefined;
  readonly analysisResults?: ((workspacePath: string) => unknown) | undefined;
  readonly analysisManifest?: ((workspacePath: string) => unknown) | undefined;
  readonly workspaceAnalysisManifest?: ((workspacePath: string) => unknown) | undefined;
  readonly analysisManifestFiles?: ((workspacePath: string) => unknown) | undefined;
  readonly listTasks?: (() => unknown) | undefined;
  readonly task?: ((taskId: string) => unknown) | undefined;
  readonly step?: ((stepId: string) => unknown) | undefined;
  readonly cancelTask?: ((taskId: string) => unknown) | undefined;
  readonly dismissTask?: ((taskId: string) => unknown) | undefined;
  readonly cancelStep?: ((stepId: string) => unknown) | undefined;
  readonly retryStep?: ((stepId: string) => unknown) | undefined;
  readonly scanRoiWorkspace?: ((workspacePath: string) => unknown) | undefined;
  readonly listAnnotationLabels?: ((workspacePath: string) => unknown) | undefined;
  readonly saveAnnotationLabels?:
    | ((input: {
        readonly workspacePath: string;
        readonly labels: ReadonlyArray<unknown>;
      }) => unknown)
    | undefined;
  readonly loadRoiFrame?: ((workspacePath: string, frame: unknown) => unknown) | undefined;
  readonly loadRoiAnnotation?: ((workspacePath: string, frame: unknown) => unknown) | undefined;
  readonly saveRoiAnnotation?: ((input: unknown) => unknown) | undefined;
  readonly smartSegment?: ((input: unknown) => unknown) | undefined;
}

const nativeSpecifier = ["@lisca", "native"].join("/");

const PANIC = /panicked at|RUST_BACKTRACE|stack backtrace|^\s+at .+:\d+:\d+/m;

export const readableReason = (cause: unknown): string => {
  const raw = cause instanceof Error ? cause.message : typeof cause === "string" ? cause : "";
  const firstLine = raw.split("\n")[0]?.trim() ?? "";
  if (firstLine === "" || PANIC.test(raw)) {
    return "The native core could not complete this operation.";
  }
  return firstLine.replace(/^Error:\s*/i, "").slice(0, 300);
};

const lookup = (
  module: Record<string, unknown>,
  names: ReadonlyArray<string>,
): ((...args: ReadonlyArray<unknown>) => unknown) | undefined => {
  for (const name of names) {
    const candidate = module[name];
    if (typeof candidate === "function") {
      return candidate.bind(module) as (...args: ReadonlyArray<unknown>) => unknown;
    }
  }
  return undefined;
};

const findBinding = (module: unknown): NativeBinding | undefined => {
  const root =
    typeof module === "object" && module !== null ? (module as Record<string, unknown>) : undefined;
  if (root === undefined) return undefined;
  const surfaces = [root, root["default"]].filter(
    (value): value is Record<string, unknown> => typeof value === "object" && value !== null,
  );
  for (const surface of surfaces) {
    const openWorkspace = lookup(surface, ["openWorkspace", "open_workspace"]);
    const loadFrame = lookup(surface, ["loadFrame", "load_frame"]);
    if (openWorkspace !== undefined && loadFrame !== undefined) {
      const webMcpToolDescriptors = lookup(surface, ["webMcpToolDescriptors"]);
      const inferenceHealth = lookup(surface, ["inferenceHealth", "inference_health"]);
      const readAssay = lookup(surface, ["readAssay", "read_assay"]);
      const saveAssay = lookup(surface, ["saveAssay", "save_assay"]);
      const inspectSource = lookup(surface, ["inspectSource", "inspect_source"]);
      const listSavedBboxPositions = lookup(surface, [
        "listSavedBboxPositions",
        "list_saved_bbox_positions",
      ]);
      const loadAlignState = lookup(surface, ["loadAlignState", "load_align_state"]);
      const detectGrid = lookup(surface, ["detectGrid", "detect_grid"]);
      const saveBbox = lookup(surface, ["saveBbox", "save_bbox"]);
      const inspectCropPosition = lookup(surface, ["inspectCropPosition", "inspect_crop_position"]);
      const startCrop = lookup(surface, ["startCrop", "start_crop"]);
      const cropProgress = lookup(surface, ["cropProgress", "crop_progress"]);
      const cropLatest = lookup(surface, ["cropLatest", "crop_latest"]);
      const cancelCrop = lookup(surface, ["cancelCrop", "cancel_crop"]);
      const startAnalysis = lookup(surface, ["startAnalysis", "start_analysis"]);
      const analysisProgress = lookup(surface, ["analysisProgress", "analysis_progress"]);
      const analysisLatest = lookup(surface, ["analysisLatest", "analysis_latest"]);
      const analysisResults = lookup(surface, ["analysisResults", "analysis_results"]);
      const analysisManifest = lookup(surface, [
        "workspaceAnalysisManifest",
        "workspace_analysis_manifest",
      ]);
      const analysisManifestFiles = lookup(surface, ["analysisManifest", "analysis_manifest"]);
      const listTasks = lookup(surface, ["listTasks", "list_tasks"]);
      const task = lookup(surface, ["task"]);
      const step = lookup(surface, ["step"]);
      const cancelTask = lookup(surface, ["cancelTask", "cancel_task"]);
      const dismissTask = lookup(surface, ["dismissTask", "dismiss_task"]);
      const cancelStep = lookup(surface, ["cancelStep", "cancel_step"]);
      const retryStep = lookup(surface, ["retryStep", "retry_step"]);
      const scanRoiWorkspace = lookup(surface, ["scanRoiWorkspace", "scan_roi_workspace"]);
      const listAnnotationLabels = lookup(surface, [
        "listAnnotationLabels",
        "list_annotation_labels",
      ]);
      const saveAnnotationLabels = lookup(surface, [
        "saveAnnotationLabels",
        "save_annotation_labels",
      ]);
      const loadRoiFrame = lookup(surface, ["loadRoiFrame", "load_roi_frame"]);
      const loadRoiAnnotation = lookup(surface, ["loadRoiAnnotation", "load_roi_annotation"]);
      const saveRoiAnnotation = lookup(surface, ["saveRoiAnnotation", "save_roi_annotation"]);
      const smartSegment = lookup(surface, ["smartSegment", "smart_segment"]);
      return {
        openWorkspace,
        loadFrame,
        webMcpToolDescriptors,
        inferenceHealth,
        ...(readAssay === undefined ? {} : { readAssay }),
        ...(saveAssay === undefined ? {} : { saveAssay }),
        ...(inspectSource === undefined ? {} : { inspectSource }),
        ...(listSavedBboxPositions === undefined ? {} : { listSavedBboxPositions }),
        ...(loadAlignState === undefined ? {} : { loadAlignState }),
        ...(detectGrid === undefined ? {} : { detectGrid }),
        ...(saveBbox === undefined ? {} : { saveBbox }),
        ...(inspectCropPosition === undefined ? {} : { inspectCropPosition }),
        ...(startCrop === undefined ? {} : { startCrop }),
        ...(cropProgress === undefined ? {} : { cropProgress }),
        ...(cropLatest === undefined ? {} : { cropLatest }),
        ...(cancelCrop === undefined ? {} : { cancelCrop }),
        ...(startAnalysis === undefined ? {} : { startAnalysis }),
        ...(analysisProgress === undefined ? {} : { analysisProgress }),
        ...(analysisLatest === undefined ? {} : { analysisLatest }),
        ...(analysisResults === undefined ? {} : { analysisResults }),
        ...(analysisManifest === undefined ? {} : { analysisManifest }),
        ...(analysisManifestFiles === undefined ? {} : { analysisManifestFiles }),
        ...(listTasks === undefined ? {} : { listTasks }),
        ...(task === undefined ? {} : { task }),
        ...(step === undefined ? {} : { step }),
        ...(cancelTask === undefined ? {} : { cancelTask }),
        ...(dismissTask === undefined ? {} : { dismissTask }),
        ...(cancelStep === undefined ? {} : { cancelStep }),
        ...(retryStep === undefined ? {} : { retryStep }),
        ...(scanRoiWorkspace === undefined ? {} : { scanRoiWorkspace }),
        ...(listAnnotationLabels === undefined ? {} : { listAnnotationLabels }),
        ...(saveAnnotationLabels === undefined ? {} : { saveAnnotationLabels }),
        ...(loadRoiFrame === undefined ? {} : { loadRoiFrame }),
        ...(loadRoiAnnotation === undefined ? {} : { loadRoiAnnotation }),
        ...(saveRoiAnnotation === undefined ? {} : { saveRoiAnnotation }),
        ...(smartSegment === undefined ? {} : { smartSegment }),
      };
    }
  }
  return undefined;
};

let pending: Promise<NativeBinding> | undefined;

const loadBinding = (): Promise<NativeBinding> => {
  pending ??= import(nativeSpecifier)
    .then((module) => {
      const binding = findBinding(module);
      if (binding === undefined) {
        throw new Error("@lisca/native does not export openWorkspace and loadFrame.");
      }
      return binding;
    })
    .catch((cause: unknown) => {
      pending = undefined;
      throw new NativeUnavailable({
        reason: `@lisca/native is unavailable: ${readableReason(cause)}`,
      });
    });
  return pending;
};

const requireBinding = Effect.tryPromise({
  try: loadBinding,
  catch: (cause) =>
    cause instanceof NativeUnavailable
      ? cause
      : new NativeUnavailable({ reason: readableReason(cause) }),
});

export const loadNativeWebMcpTools = requireBinding.pipe(
  Effect.flatMap((binding) =>
    Effect.try({
      try: (): unknown => {
        const catalog = binding.webMcpToolDescriptors?.();
        return typeof catalog === "string" ? JSON.parse(catalog) : [];
      },
      catch: (cause) => new NativeUnavailable({ reason: readableReason(cause) }),
    }),
  ),
  Effect.catchTag("NativeUnavailable", () => Effect.succeed([])),
);

const optional = Schema.optional(Schema.NullishOr(Schema.String));

const RawSourceSchema = Schema.Struct({
  kind: Schema.String,
  path: Schema.String,
  subfolderTemplate: optional,
  filenameTemplate: optional,
});

const RawSampleSchema = Schema.Struct({
  name: Schema.String,
  positions: Schema.String,
  segmentationChannel: Schema.optional(Schema.NullishOr(Schema.Int)),
  signalChannels: Schema.Array(Schema.Int),
});

const RawAssaySchema = Schema.Struct({
  name: optional,
  assayType: Schema.String,
  intervalSeconds: Schema.optional(Schema.NullishOr(Schema.Number)),
  samples: Schema.Array(RawSampleSchema),
  defaultSegmentationChannel: Schema.optional(Schema.NullishOr(Schema.Int)),
  defaultSignalChannels: Schema.Array(Schema.Int),
  source: Schema.optional(Schema.NullishOr(RawSourceSchema)),
});

const RawWorkspaceSchema = Schema.Struct({
  version: Schema.Int,
  path: Schema.String,
  stage: Schema.String,
  assay: Schema.optional(Schema.NullishOr(RawAssaySchema)),
  assayError: optional,
  bboxPositions: Schema.Array(Schema.Int),
  roiPositions: Schema.Array(Schema.Int),
  roiCount: Schema.Int,
  hasAnnotations: Schema.Boolean,
  hasAnalysis: Schema.Boolean,
});

const toOverview = (raw: Schema.Schema.Type<typeof RawWorkspaceSchema>): WorkspaceOverview => ({
  workspacePath: raw.path,
  stage: raw.stage,
  assayType: raw.assay?.assayType ?? null,
  assayName: raw.assay?.name ?? null,
  assayError: raw.assayError ?? null,
  intervalSeconds: raw.assay?.intervalSeconds ?? null,
  samples: (raw.assay?.samples ?? []).map((sample) => ({
    name: sample.name,
    positions: sample.positions,
    segmentationChannel: sample.segmentationChannel ?? null,
    signalChannels: [...sample.signalChannels],
  })),
  sourceKind: raw.assay?.source?.kind ?? null,
  sourcePath: raw.assay?.source?.path ?? null,
  alignedPositions: [...raw.bboxPositions],
  roiPositions: [...raw.roiPositions],
  roiCount: raw.roiCount,
  hasAnnotations: raw.hasAnnotations,
  hasAnalysis: raw.hasAnalysis,
});

const decodeOverview = (
  workspacePath: string,
  raw: unknown,
): Effect.Effect<WorkspaceOverview, WorkspaceUnreadable> =>
  Schema.decodeUnknownEffect(RawWorkspaceSchema)(raw).pipe(
    Effect.map(toOverview),
    Effect.mapError(
      () =>
        new WorkspaceUnreadable({
          workspacePath,
          reason: "The native core returned an unexpected workspace summary.",
        }),
    ),
    Effect.map((overview) => ({ ...overview, workspacePath })),
  );

const decodeFrame = (
  source: SourceDescriptor,
  raw: unknown,
): Effect.Effect<LoadedFrame, FrameUnreadable> =>
  Effect.try({
    try: () => {
      const frame = raw as {
        readonly width?: unknown;
        readonly height?: unknown;
        readonly pixels?: unknown;
        readonly contrast?: { readonly min?: unknown; readonly max?: unknown };
      };
      const { width, height, pixels } = frame;
      if (
        typeof width !== "number" ||
        typeof height !== "number" ||
        !(pixels instanceof Uint16Array) ||
        pixels.length !== width * height
      ) {
        throw new Error("frame");
      }
      const min = frame.contrast?.min;
      const max = frame.contrast?.max;
      if (typeof min !== "number" || typeof max !== "number") {
        throw new Error("contrast");
      }
      return { width, height, contrastMin: min, contrastMax: max, pixels };
    },
    catch: () =>
      new FrameUnreadable({
        sourcePath: source.path,
        reason: "The native core returned an unexpected frame.",
      }),
  });

const RawSourceSummarySchema = Schema.Struct({
  version: Schema.Int,
  source: RawSourceSchema,
  positions: Schema.Array(Schema.Int),
  positionLabels: Schema.optional(Schema.Array(Schema.String)),
  channels: Schema.Array(Schema.Int),
  times: Schema.Array(Schema.Int),
  zSlices: Schema.Array(Schema.Int),
});

const decodeSourceInspection = (
  requested: SourceDescriptor,
  raw: unknown,
): Effect.Effect<SourceInspection, SourceUnreadable> =>
  Schema.decodeUnknownEffect(RawSourceSummarySchema)(raw).pipe(
    Effect.map((summary) => ({
      kind: summary.source.kind,
      path: summary.source.path,
      positions: [...summary.positions],
      labels:
        summary.positionLabels !== undefined &&
        summary.positionLabels.length === summary.positions.length
          ? summary.positionLabels
          : summary.positions.map((value, index) =>
              summary.source.kind === "folder" ? String(value) : String(index + 1),
            ),
      channels: [...summary.channels],
      times: [...summary.times],
      zSlices: [...summary.zSlices],
    })),
    Effect.mapError(
      () =>
        new SourceUnreadable({
          sourcePath: requested.path,
          reason: "The native core returned an unexpected source scan.",
        }),
    ),
  );

const hostReadAssay = (workspacePath: string): Effect.Effect<string, AssayUnreadable> =>
  Effect.tryPromise({
    try: () => readFile(join(workspacePath, "assay.json"), "utf8"),
    catch: (cause) => {
      const message = readableReason(cause);
      return new AssayUnreadable({
        workspacePath,
        reason: message.includes("ENOENT")
          ? `${join(workspacePath, "assay.json")} does not exist`
          : `failed to read ${join(workspacePath, "assay.json")}: ${message}`,
      });
    },
  });

/**
 * The Bun host's `FullstackApi`: real `@lisca/native` operations for workspace,
 * assay, source and frame work, plus Bun/Node filesystem code for the generic
 * host directory picker (never new NAPI fs methods).
 */
const makeLayer = (
  load: Effect.Effect<NativeBinding, NativeUnavailable>,
  policy: FsRootPolicy = defaultFsRootPolicy(),
): Layer.Layer<FullstackApi> => {
  /**
   * Reject any caller-selected path that is not inside the server's roots
   * before it reaches native code or `node:fs`. The error reason never carries
   * the offending path, and `realpath` resolves symlinks before containment.
   */
  const guardPath = <E>(path: string, makeError: (reason: string) => E): Effect.Effect<string, E> =>
    Effect.tryPromise({
      try: async () => {
        const resolution = await authorizeExistingPath(policy, path);
        if (resolution.kind !== "ok") throw new FsAccessError(resolution.kind);
        return resolution.canonicalPath;
      },
      catch: (cause) =>
        makeError(
          cause instanceof FsAccessError && cause.kind === "notFound"
            ? FS_PATH_NOT_FOUND_REASON
            : FS_ACCESS_DENIED_REASON,
        ),
    });

  /**
   * Folder readers list entries below the source path and open the files they
   * match. Check the whole tree, not only the folder realpath, so a symlink
   * entry cannot make the native core read pixels outside the roots.
   */
  const guardSourcePath = <E>(
    path: string,
    makeError: (reason: string) => E,
  ): Effect.Effect<string, E> =>
    Effect.tryPromise({
      try: () => assertSourcePathAuthorized(policy, path),
      catch: (cause) =>
        makeError(
          cause instanceof FsAccessError && cause.kind === "notFound"
            ? FS_PATH_NOT_FOUND_REASON
            : FS_ACCESS_DENIED_REASON,
        ),
    });

  /**
   * The runtime loads `data.path` from the workspace's persisted `assay.json`
   * when analysis builds its source catalog. That path never passes through an
   * HTTP query parameter, so it needs the same root check. A missing or invalid
   * document is left to the native core to report; only an actual persisted
   * source path is guarded here.
   */
  const guardAssaySource = <E>(
    workspacePath: string,
    makeError: (reason: string) => E,
  ): Effect.Effect<void, E> =>
    Effect.gen(function* () {
      const text = yield* Effect.promise(() =>
        readFile(join(workspacePath, "assay.json"), "utf8").catch(() => undefined),
      );
      if (text === undefined) return;
      // Extract `data.path` without the full contract decoder: the native core
      // is the schema authority, and a document it accepts must not skip the
      // root check because a stricter front-end decoder rejected another field.
      let parsed: unknown;
      try {
        parsed = JSON.parse(text);
      } catch {
        return;
      }
      const data =
        typeof parsed === "object" && parsed !== null
          ? (parsed as { readonly data?: unknown }).data
          : undefined;
      const sourcePath =
        typeof data === "object" && data !== null
          ? (data as { readonly path?: unknown }).path
          : undefined;
      if (typeof sourcePath !== "string" || sourcePath.trim() === "") return;
      yield* guardSourcePath(sourcePath, makeError);
    });

  const inspectSource = (source: SourceDescriptor) =>
    Effect.gen(function* () {
      yield* guardSourcePath(
        source.path,
        (reason) => new SourceUnreadable({ sourcePath: source.path, reason }),
      );
      const binding = yield* load;
      if (binding.inspectSource === undefined) {
        return yield* Effect.fail(
          new NativeUnavailable({ reason: "@lisca/native does not expose inspectSource." }),
        );
      }
      const raw = yield* Effect.tryPromise({
        try: () => Promise.resolve(binding.inspectSource!(source)),
        catch: (cause) =>
          new SourceUnreadable({ sourcePath: source.path, reason: readableReason(cause) }),
      });
      return yield* decodeSourceInspection(source, raw);
    });

  const readExcludedRois = (workspacePath: string) =>
    Effect.gen(function* () {
      const failure = (reason: string) => new AnalysisUnavailable({ workspacePath, reason });
      const workspace = yield* guardPath(workspacePath, failure);
      return yield* Effect.tryPromise({
        try: () => readExclusions(workspace),
        catch: (cause) => failure(readableReason(cause)),
      });
    });

  const sampleOwnership = (workspacePath: string, checkCurrent: boolean) =>
    Effect.gen(function* () {
      const failure = (reason: string) => new AnalysisUnavailable({ workspacePath, reason });
      const published = yield* Effect.tryPromise({
        try: () => publishedOwnership(workspacePath),
        catch: (cause) => failure(readableReason(cause)),
      });
      // The gallery describes the published run. A new exclusion also affects
      // the next run, whose assay may have changed since publication.
      if (!checkCurrent) return { published, current: undefined };
      const text = yield* Effect.tryPromise({
        try: () => assayJsonForOwnership(workspacePath),
        catch: () => failure("Could not read assay.json to verify sample ownership."),
      });
      if (text === undefined) return { published, current: undefined };
      const form = formFromDocument(documentFromJson(workspacePath, text));
      const source = sourceDescriptorFromForm(form);
      const unavailable = failure(
        "Could not verify sample positions. Check the acquisition in Metadata before saving.",
      );
      if (!source) return yield* Effect.fail(unavailable);
      const scan = yield* inspectSource(source).pipe(Effect.mapError(() => unavailable));
      const current = assaySampleOwnership(form, scan);
      if (!current) return yield* Effect.fail(unavailable);
      return { published, current };
    });

  return Layer.succeed(
    FullstackApi,
    FullstackApi.of({
      readInferenceStatus: () =>
        Effect.gen(function* () {
          const binding = yield* load;
          const health = binding.inferenceHealth;
          if (health === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "The host does not expose inference status." }),
            );
          }
          const unreadable = new NativeUnavailable({
            reason: "The inference status could not be read.",
          });
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(health()),
            catch: () => unreadable,
          });
          return yield* Schema.decodeUnknownEffect(InferenceStatusSchema)(raw).pipe(
            Effect.mapError(() => unreadable),
          );
        }),
      readWorkspace: (workspacePath) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new WorkspaceUnreadable({ workspacePath, reason }),
          );
          const binding = yield* load;
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.openWorkspace(workspacePath)),
            catch: (cause) =>
              new WorkspaceUnreadable({ workspacePath, reason: readableReason(cause) }),
          });
          return yield* decodeOverview(workspacePath, raw);
        }),

      readAssayDocument: (workspacePath) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AssayUnreadable({ workspacePath, reason }),
          );
          const binding = yield* load.pipe(
            Effect.catchTag("NativeUnavailable", () => Effect.succeed(undefined)),
          );
          let text = "";
          let errors: Array<string> = [];
          if (binding?.readAssay !== undefined) {
            const raw = yield* Effect.tryPromise({
              try: () => Promise.resolve(binding.readAssay!(workspacePath)),
              catch: (cause) =>
                new AssayUnreadable({ workspacePath, reason: readableReason(cause) }),
            });
            const document = raw as {
              readonly json?: unknown;
              readonly errors?: unknown;
              readonly valid?: unknown;
            };
            text = typeof document.json === "string" ? document.json : "";
            errors = Array.isArray(document.errors)
              ? document.errors.filter((error): error is string => typeof error === "string")
              : [];
          } else {
            // The core is absent or older than readAssay. Reading text is host
            // behavior; the canonical parser still validates it.
            const read = yield* hostReadAssay(workspacePath).pipe(
              Effect.catchTag("AssayUnreadable", (error) =>
                error.reason.includes("does not exist") ? Effect.succeed("") : Effect.fail(error),
              ),
            );
            text = read;
          }
          const document = documentFromJson(workspacePath, text, errors);
          return text.trim() === "" && errors.length === 0
            ? { ...document, errors: [`${join(workspacePath, "assay.json")} does not exist`] }
            : document;
        }),

      saveAssayDocument: (workspacePath, json) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AssaySaveRejected({ workspacePath, reason }),
          );
          const document = documentFromJson(workspacePath, json);
          if (!document.valid || document.summary === null) {
            return yield* Effect.fail(
              new AssaySaveRejected({
                workspacePath,
                reason: document.errors.join("; ") || "assay.json did not parse.",
              }),
            );
          }
          // A direct assay edit must not persist a source path that the runtime
          // would later read from outside the configured roots.
          const sourcePath = document.summary.data.path;
          if (sourcePath.trim() !== "") {
            yield* guardPath(
              sourcePath,
              (reason) => new AssaySaveRejected({ workspacePath, reason }),
            );
          }
          const binding = yield* load;
          if (binding.saveAssay === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({
                reason:
                  "@lisca/native does not expose saveAssay yet; the Metadata save is not faked.",
              }),
            );
          }
          yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.saveAssay!({ workspacePath, json })),
            catch: (cause) =>
              new AssaySaveRejected({
                workspacePath,
                reason: readableReason(cause),
              }),
          });
          return { path: workspacePath, summary: document.summary } satisfies SaveAssayResult;
        }),

      inspectSource,

      listDirectory: (path) =>
        Effect.tryPromise({
          try: async (): Promise<HostDirectory> => {
            if (path === null && policy.mode === "configured" && policy.roots.length > 1) {
              return {
                path: null,
                parent: null,
                entries: policy.roots.map((root) => ({
                  name: basename(root) || root,
                  path: root,
                  isDirectory: true,
                })),
              };
            }
            // Local development keeps the host folder picker ergonomic. The
            // configured (Docker/production) policy confines browsing to its
            // mount roots so a remote caller cannot enumerate the host.
            const target =
              path === null
                ? policy.mode === "configured"
                  ? (policy.roots[0] ?? "")
                  : homedir()
                : resolve(path);
            if (target === "") throw new FsAccessError("denied");
            if (policy.mode === "configured") {
              await assertPathAuthorized(policy, target);
            }
            const entries = await readdir(target, { withFileTypes: true });
            const parent = dirname(target);
            const visibleParent =
              parent === target
                ? null
                : policy.mode === "configured"
                  ? await assertPathAuthorized(policy, parent).then(
                      () => parent,
                      () => (policy.roots.length > 1 ? "" : null),
                    )
                  : parent;
            const mapped = await Promise.all(
              entries.map(async (entry) => ({
                name: entry.name,
                path: join(target, entry.name),
                isDirectory: entry.isDirectory(),
              })),
            );
            mapped.sort((left, right) =>
              left.isDirectory === right.isDirectory
                ? left.name.localeCompare(right.name)
                : left.isDirectory
                  ? -1
                  : 1,
            );
            return {
              path: target,
              parent: visibleParent,
              entries: mapped,
            };
          },
          catch: (cause) => new HostUnavailable({ reason: readableReason(cause) }),
        }),

      createDirectory: (parentPath, name) =>
        Effect.tryPromise({
          try: async () => {
            const trimmed = name.trim();
            if (trimmed === "" || trimmed === "." || trimmed === ".." || /[\\/]/.test(trimmed)) {
              throw new Error("Folder name must be a single path segment.");
            }
            // A write is never allowed to escape the configured roots.
            await assertPathAuthorized(policy, parentPath);
            const parent = await stat(parentPath);
            if (!parent.isDirectory()) {
              throw new Error("The requested parent is not a folder.");
            }
            const path = join(parentPath, trimmed);
            await mkdir(path);
            return { path };
          },
          catch: (cause) => new HostUnavailable({ reason: readableReason(cause) }),
        }),

      listSavedBboxPositions: (workspacePath) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AlignUnreadable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.listSavedBboxPositions === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({
                reason: "@lisca/native does not expose listSavedBboxPositions.",
              }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.listSavedBboxPositions!(workspacePath)),
            catch: (cause) => new AlignUnreadable({ workspacePath, reason: readableReason(cause) }),
          });
          if (!Array.isArray(raw) || !raw.every((value) => typeof value === "number")) {
            return yield* Effect.fail(
              new AlignUnreadable({
                workspacePath,
                reason: "The align core returned unreadable positions.",
              }),
            );
          }
          return raw as ReadonlyArray<number>;
        }),

      loadAlignState: (workspacePath, pos) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AlignUnreadable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.loadAlignState === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose loadAlignState." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.loadAlignState!(workspacePath, pos)),
            catch: (cause) => new AlignUnreadable({ workspacePath, reason: readableReason(cause) }),
          });
          if (raw === null || raw === undefined) return null;
          return raw as SavedAlignState;
        }),

      detectGrid: (input) =>
        Effect.gen(function* () {
          yield* guardSourcePath(
            input.source.path,
            (reason) => new AlignUnreadable({ workspacePath: input.source.path, reason }),
          );
          const binding = yield* load;
          if (binding.detectGrid === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose detectGrid." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.detectGrid!(input)),
            catch: (cause) =>
              new AlignUnreadable({
                workspacePath: input.source.path,
                reason: readableReason(cause),
              }),
          });
          return raw as DetectGridResult;
        }),

      saveBbox: (input: SaveBboxInput) =>
        Effect.gen(function* () {
          yield* guardPath(
            input.workspacePath,
            (reason) =>
              new AlignSaveRejected({ workspacePath: input.workspacePath, pos: input.pos, reason }),
          );
          const binding = yield* load;
          if (binding.saveBbox === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose saveBbox." }),
            );
          }
          // Align sends null when drift is cleared. The addon expects an omitted object.
          const { drift, ...alignState } = input.alignState ?? {};
          const nativeInput = {
            ...input,
            alignState: {
              ...alignState,
              ...(drift === null || drift === undefined ? {} : { drift }),
              workspacePath: input.workspacePath,
              pos: input.pos,
            },
          };
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.saveBbox!(nativeInput)),
            catch: (cause) =>
              new AlignSaveRejected({
                workspacePath: input.workspacePath,
                pos: input.pos,
                reason: readableReason(cause),
              }),
          });
          return raw as SaveBboxResult;
        }),

      inspectCropPosition: (input: CropPositionInput) =>
        Effect.gen(function* () {
          yield* guardPath(
            input.workspacePath,
            (reason) => new CropUnavailable({ workspacePath: input.workspacePath, reason }),
          );
          yield* guardSourcePath(
            input.source.path,
            (reason) => new CropUnavailable({ workspacePath: input.workspacePath, reason }),
          );
          yield* guardAssaySource(
            input.workspacePath,
            (reason) => new CropUnavailable({ workspacePath: input.workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.inspectCropPosition === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({
                reason: "@lisca/native does not expose inspectCropPosition.",
              }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.inspectCropPosition!(input)),
            catch: (cause) =>
              new CropUnavailable({
                workspacePath: input.workspacePath,
                reason: readableReason(cause),
              }),
          });
          return raw as CropPosition;
        }),

      startCrop: (input: CropRequest) =>
        Effect.gen(function* () {
          yield* guardPath(
            input.workspacePath,
            (reason) => new CropUnavailable({ workspacePath: input.workspacePath, reason }),
          );
          yield* guardSourcePath(
            input.source.path,
            (reason) => new CropUnavailable({ workspacePath: input.workspacePath, reason }),
          );
          yield* guardAssaySource(
            input.workspacePath,
            (reason) => new CropUnavailable({ workspacePath: input.workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.startCrop === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose startCrop." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.startCrop!(input)),
            catch: (cause) =>
              new CropUnavailable({
                workspacePath: input.workspacePath,
                reason: readableReason(cause),
              }),
          });
          return raw as CropStartResult;
        }),

      cropProgress: (requestId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.cropProgress === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose cropProgress." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.cropProgress!(requestId)),
            catch: (cause) =>
              new CropUnavailable({ workspacePath: "", reason: readableReason(cause) }),
          });
          return (raw ?? null) as CropProgress | null;
        }),

      cropLatest: (workspacePath) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new CropUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.cropLatest === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose cropLatest." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.cropLatest!(workspacePath)),
            catch: (cause) => new CropUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return (raw ?? null) as CropProgress | null;
        }),

      cancelCrop: (requestId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.cancelCrop === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose cancelCrop." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.cancelCrop!(requestId)),
            catch: (cause) =>
              new CropUnavailable({ workspacePath: "", reason: readableReason(cause) }),
          });
          return (raw ?? null) as CropProgress | null;
        }),

      startAnalysis: (workspacePath, requestId) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnalysisUnavailable({ workspacePath, reason }),
          );
          // The runtime reads this persisted source path directly; do not let a
          // hand-edited assay bypass the query-root policy.
          yield* guardAssaySource(
            workspacePath,
            (reason) => new AnalysisUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.startAnalysis === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose startAnalysis." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.startAnalysis!({ workspacePath, requestId })),
            catch: (cause) =>
              new AnalysisUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return raw as AnalysisProgress;
        }),

      analysisProgress: (requestId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.analysisProgress === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose analysisProgress." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.analysisProgress!(requestId)),
            catch: (cause) =>
              new AnalysisUnavailable({ workspacePath: "", reason: readableReason(cause) }),
          });
          return (raw ?? null) as AnalysisProgress | null;
        }),

      analysisLatest: (workspacePath) =>
        Effect.gen(function* () {
          const workspace = yield* guardPath(
            workspacePath,
            (reason) => new AnalysisUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.analysisLatest === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose analysisLatest." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.analysisLatest!(workspace)),
            catch: (cause) =>
              new AnalysisUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          const progress = (raw ?? null) as AnalysisProgress | null;
          if (progress?.status !== "completed") return progress;
          const { published } = yield* sampleOwnership(workspace, false);
          return published
            ? { ...progress, publishedWorkspace: workspace, samplePositions: published.samples }
            : progress;
        }),

      analysisResults: (workspacePath) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnalysisUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.analysisResults === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose analysisResults." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.analysisResults!(workspacePath)),
            catch: (cause) =>
              new AnalysisUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return (raw ?? null) as AnalysisProgress | null;
        }),

      analysisManifest: (workspacePath) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnalysisUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.analysisManifest === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose analysisManifest." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.analysisManifest!(workspacePath)),
            catch: (cause) =>
              new AnalysisUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return raw as AnalysisManifest;
        }),

      // Inspector subscriptions start after hydration. The browser reads through
      // the host's workspace- and publication-checked files endpoint.
      readTraceTable: () =>
        Effect.fail(new NativeUnavailable({ reason: "Trace inspection requires the browser." })),

      readExcludedRois,

      saveExcludedRois: (workspacePath, document, expected = { version: 1, excluded: [] }) =>
        Effect.gen(function* () {
          const failure = (reason: string) => new AnalysisUnavailable({ workspacePath, reason });
          const workspace = yield* guardPath(workspacePath, failure);
          const input = yield* Schema.decodeUnknownEffect(
            Schema.Struct({
              document: ExcludedRoisDocumentSchema,
              expected: ExcludedRoisDocumentSchema,
            }),
          )({ document, expected }).pipe(
            Effect.mapError(() => failure("Excluded ROIs document is invalid.")),
          );
          // Removing obsolete exclusions must remain possible after changing an assay.
          const added = input.document.excluded.filter(
            (entry) =>
              !input.expected.excluded.some(
                (old) =>
                  old.sample === entry.sample && old.pos === entry.pos && old.roi === entry.roi,
              ),
          );
          if (added.length > 0) {
            const { published, current } = yield* sampleOwnership(workspace, true);
            for (const { sample, pos } of added) {
              if (
                (published && !sampleOwnsPosition(published.samples, sample, pos)) ||
                (current && !sampleOwnsPosition(current.samples, sample, pos))
              ) {
                return yield* Effect.fail(
                  failure(
                    "Position " +
                      pos +
                      " does not belong exclusively to " +
                      sample +
                      ". Check the sample and Position in Metadata.",
                  ),
                );
              }
              const prior = published?.sample_names?.[sample];
              if (current && typeof prior === "string" && current.names.get(sample) !== prior)
                return yield* Effect.fail(
                  failure(
                    "The sample name has changed since analysis. Check Metadata before excluding ROIs.",
                  ),
                );
            }
          }
          yield* Effect.tryPromise({
            try: () => saveExclusions(workspace, input.document, input.expected),
            catch: (cause) => failure(readableReason(cause)),
          });
          return input.document;
        }),

      listTasks: () =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.listTasks === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose listTasks." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.listTasks!()),
            catch: (cause) => new TaskUnavailable({ reason: readableReason(cause) }),
          });
          return raw as TaskSummary[];
        }),

      task: (taskId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.task === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose task." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.task!(taskId)),
            catch: (cause) => new TaskUnavailable({ reason: readableReason(cause) }),
          });
          return raw as TaskDetail;
        }),

      step: (stepId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.step === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose step." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.step!(stepId)),
            catch: (cause) => new TaskUnavailable({ reason: readableReason(cause) }),
          });
          return raw as StepDetail;
        }),

      cancelTask: (taskId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.cancelTask === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose cancelTask." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.cancelTask!(taskId)),
            catch: (cause) => new TaskUnavailable({ reason: readableReason(cause) }),
          });
          return raw as TaskDetail;
        }),

      dismissTask: (taskId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.dismissTask === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose dismissTask." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.dismissTask!(taskId)),
            catch: (cause) => new TaskUnavailable({ reason: readableReason(cause) }),
          });
          return raw as TaskDetail;
        }),

      cancelStep: (stepId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.cancelStep === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose cancelStep." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.cancelStep!(stepId)),
            catch: (cause) => new TaskUnavailable({ reason: readableReason(cause) }),
          });
          return raw as TaskDetail;
        }),

      retryStep: (stepId) =>
        Effect.gen(function* () {
          const binding = yield* load;
          if (binding.retryStep === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose retryStep." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.retryStep!(stepId)),
            catch: (cause) => new TaskUnavailable({ reason: readableReason(cause) }),
          });
          return raw as TaskDetail;
        }),

      scanRoiWorkspace: (workspacePath) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnnotateUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.scanRoiWorkspace === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose scanRoiWorkspace." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.scanRoiWorkspace!(workspacePath)),
            catch: (cause) =>
              new AnnotateUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return raw as RoiWorkspaceScan;
        }),

      listAnnotationLabels: (workspacePath) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnnotateUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.listAnnotationLabels === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({
                reason: "@lisca/native does not expose listAnnotationLabels.",
              }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.listAnnotationLabels!(workspacePath)),
            catch: (cause) =>
              new AnnotateUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return raw as AnnotationLabel[];
        }),

      saveAnnotationLabels: (workspacePath, labels) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnnotateUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.saveAnnotationLabels === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({
                reason: "@lisca/native does not expose saveAnnotationLabels.",
              }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.saveAnnotationLabels!({ workspacePath, labels })),
            catch: (cause) =>
              new AnnotateUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return raw as AnnotationLabel[];
        }),

      loadRoiFrame: (workspacePath, frame: RoiFrameIndex) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new FrameUnreadable({ sourcePath: workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.loadRoiFrame === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose loadRoiFrame." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.loadRoiFrame!(workspacePath, frame)),
            catch: (cause) =>
              new FrameUnreadable({ sourcePath: workspacePath, reason: readableReason(cause) }),
          });
          return yield* decodeFrame({ path: workspacePath, kind: "roi" }, raw);
        }),

      loadRoiAnnotation: (workspacePath, frame) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnnotateUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.loadRoiAnnotation === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose loadRoiAnnotation." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.loadRoiAnnotation!(workspacePath, frame)),
            catch: (cause) =>
              new AnnotateUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return raw as LoadedRoiAnnotation;
        }),

      saveRoiAnnotation: (workspacePath, frame, annotation) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnnotateUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.saveRoiAnnotation === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose saveRoiAnnotation." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () =>
              Promise.resolve(binding.saveRoiAnnotation!({ workspacePath, frame, ...annotation })),
            catch: (cause) =>
              new AnnotateUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          return raw as RoiFrameAnnotation;
        }),

      smartSegment: (workspacePath, frame, points: ReadonlyArray<SmartSegmentPoint>, contrast) =>
        Effect.gen(function* () {
          yield* guardPath(
            workspacePath,
            (reason) => new AnnotateUnavailable({ workspacePath, reason }),
          );
          const binding = yield* load;
          if (binding.smartSegment === undefined) {
            return yield* Effect.fail(
              new NativeUnavailable({ reason: "@lisca/native does not expose smartSegment." }),
            );
          }
          const raw = yield* Effect.tryPromise({
            try: () =>
              Promise.resolve(
                binding.smartSegment!({
                  workspacePath,
                  frame,
                  points,
                  ...(contrast === undefined ? {} : { contrast }),
                }),
              ),
            catch: (cause) =>
              new AnnotateUnavailable({ workspacePath, reason: readableReason(cause) }),
          });
          const typed = raw as { version: number; width: number; height: number; mask: Uint8Array };
          return {
            version: typed.version,
            width: typed.width,
            height: typed.height,
            mask: typed.mask,
          } satisfies SmartSegmentResult;
        }),

      loadFrame: (source, frame: FrameIndex) =>
        Effect.gen(function* () {
          yield* guardSourcePath(
            source.path,
            (reason) => new FrameUnreadable({ sourcePath: source.path, reason }),
          );
          const binding = yield* load;
          const raw = yield* Effect.tryPromise({
            try: () => Promise.resolve(binding.loadFrame(source, frame)),
            catch: (cause) =>
              new FrameUnreadable({ sourcePath: source.path, reason: readableReason(cause) }),
          });
          return yield* decodeFrame(source, raw);
        }),
    }),
  );
};

/** The production layer: resolve the addon on first use. */
export const layerNativeApi = makeLayer(requireBinding);

/** A test seam with an already-resolved binding. The addon is still the real one. */
export const layerNativeApiWith = (
  binding: NativeBinding,
  policy?: FsRootPolicy,
): Layer.Layer<FullstackApi> => makeLayer(Effect.succeed(binding), policy ?? defaultFsRootPolicy());

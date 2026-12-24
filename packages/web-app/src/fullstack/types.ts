import {
  AssayAnalysisConfigSchema,
  AssayIntervalUnitSchema,
  AssayJsonFileSchema,
  AssayTypeSchema,
  type AppAssayId,
  type AssayAnalysisConfig,
  type AssayJsonFile,
  type AppIntervalUnit,
  type AppAssaySampleRow,
  type AppDataSourceKind,
} from "@lisca/client/app/assay-document";
import { Schema } from "effect";

/**
 * Wire types for the fullstack product.
 *
 * These are browser-local DTOs for the `${API_PREFIX}/*` transport. They are not
 * a generated Rust OpenAPI surface, and they do not mirror one. The canonical
 * `assay.json` shape still comes from `@lisca/contracts`, re-exported through
 * `@lisca/client`.
 */

export const SampleSummarySchema = Schema.Struct({
  name: Schema.String,
  /** Positions as the assay stores them, e.g. `"0:4,20:24"`. */
  positions: Schema.String,
  segmentationChannel: Schema.NullOr(Schema.Int),
  signalChannels: Schema.Array(Schema.Int),
});

export const WorkspaceOverviewSchema = Schema.Struct({
  workspacePath: Schema.String,
  stage: Schema.String,
  assayType: Schema.NullOr(Schema.String),
  assayName: Schema.NullOr(Schema.String),
  assayError: Schema.NullOr(Schema.String),
  intervalSeconds: Schema.NullOr(Schema.Number),
  samples: Schema.Array(SampleSummarySchema),
  sourceKind: Schema.NullOr(Schema.String),
  sourcePath: Schema.NullOr(Schema.String),
  alignedPositions: Schema.Array(Schema.Int),
  roiPositions: Schema.Array(Schema.Int),
  roiCount: Schema.Int,
  hasAnnotations: Schema.Boolean,
  hasAnalysis: Schema.Boolean,
});
export type WorkspaceOverview = typeof WorkspaceOverviewSchema.Type;

/** Where a frame or an inspected acquisition comes from. */
export const SourceDescriptorSchema = Schema.Struct({
  kind: Schema.String,
  path: Schema.String,
  subfolderTemplate: Schema.optional(Schema.String),
  filenameTemplate: Schema.optional(Schema.String),
});
export type SourceDescriptor = typeof SourceDescriptorSchema.Type;

export const FrameIndexValueSchema = Schema.Int.check(
  Schema.isGreaterThanOrEqualTo(0),
  Schema.isLessThanOrEqualTo(4_294_967_295),
);

const validCropIndex = Schema.is(FrameIndexValueSchema);

export const parseCropIndex = (text: string): number | null => {
  const value = Number(text);
  return /^\d+$/.test(text.trim()) && validCropIndex(value) ? value : null;
};

export const FrameIndexSchema = Schema.Struct({
  pos: FrameIndexValueSchema,
  channel: FrameIndexValueSchema,
  time: FrameIndexValueSchema,
  z: FrameIndexValueSchema,
});
export type FrameIndex = typeof FrameIndexSchema.Type;

/**
 * One frame from the native core. Pixels stay a `Uint16Array` on the server and
 * cross the browser transport as the binary `LSF1` container, never as JSON.
 */
export interface LoadedFrame {
  readonly width: number;
  readonly height: number;
  readonly contrastMin: number;
  readonly contrastMax: number;
  readonly pixels: Uint16Array;
}

export const SourceInspectionSchema = Schema.Struct({
  kind: Schema.String,
  path: Schema.String,
  positions: Schema.Array(Schema.Int),
  /** Display labels for `positions`, in the same order. */
  labels: Schema.Array(Schema.String),
  channels: Schema.Array(Schema.Int),
  times: Schema.Array(Schema.Int),
  zSlices: Schema.Array(Schema.Int),
});
export type SourceInspection = typeof SourceInspectionSchema.Type;

/** A complete `assay.json`, including the exact text the host read. */
export const AssayDocumentSchema = Schema.Struct({
  version: Schema.Int,
  path: Schema.String,
  valid: Schema.Boolean,
  errors: Schema.Array(Schema.String),
  json: Schema.String,
  summary: Schema.NullOr(AssayJsonFileSchema),
});
export type AssayDocument = typeof AssayDocumentSchema.Type;

export const SaveAssayResultSchema = Schema.Struct({
  path: Schema.String,
  summary: AssayJsonFileSchema,
});
export type SaveAssayResult = typeof SaveAssayResultSchema.Type;

export const HostEntrySchema = Schema.Struct({
  name: Schema.String,
  path: Schema.String,
  isDirectory: Schema.Boolean,
});
export type HostEntry = typeof HostEntrySchema.Type;

export const HostDirectorySchema = Schema.Struct({
  path: Schema.NullOr(Schema.String),
  parent: Schema.NullOr(Schema.String),
  entries: Schema.Array(HostEntrySchema),
});
export type HostDirectory = typeof HostDirectorySchema.Type;

export const CreateDirectoryResultSchema = Schema.Struct({ path: Schema.String });
export type CreateDirectoryResult = typeof CreateDirectoryResultSchema.Type;

/** A serializable Metadata form. The form is the Model; nothing lives in a module registry. */
export const MetadataSampleSchema = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  positions: Schema.String,
  segmentation: Schema.String,
  signal: Schema.String,
});
export type MetadataSample = typeof MetadataSampleSchema.Type;

export const FolderTemplateSchema = Schema.Struct({
  subfolder: Schema.String,
  filename: Schema.String,
});
export type FolderTemplate = typeof FolderTemplateSchema.Type;

export const MetadataFormSchema = Schema.Struct({
  assayId: Schema.NullOr(AssayTypeSchema),
  name: Schema.String,
  dataSourceKind: Schema.NullOr(Schema.Literals(["folder", "nd2", "czi"])),
  dataPath: Schema.String,
  folderTemplate: FolderTemplateSchema,
  workspacePath: Schema.String,
  intervalValue: Schema.NullOr(Schema.Number),
  intervalUnit: AssayIntervalUnitSchema,
  samples: Schema.Array(MetadataSampleSchema),
  segmentationChannel: Schema.String,
  signalChannel: Schema.String,
  piIntensityThreshold: Schema.String,
  analysis: Schema.NullOr(AssayAnalysisConfigSchema),
  positionIndexVersion: Schema.NullOr(Schema.Int),
});
export type MetadataForm = typeof MetadataFormSchema.Type;
export type MetadataAssayId = AppAssayId;
export type MetadataIntervalUnit = AppIntervalUnit;
export type MetadataSampleRow = AppAssaySampleRow;
export type MetadataAnalysis = AssayAnalysisConfig;
export type MetadataSourceKind = AppDataSourceKind;
export type MetadataDocument = AssayJsonFile;

export class WorkspaceUnreadable extends Schema.TaggedError<WorkspaceUnreadable>()(
  "WorkspaceUnreadable",
  {
    workspacePath: Schema.String,
    reason: Schema.String,
  },
) {}

export class AssayUnreadable extends Schema.TaggedError<AssayUnreadable>()("AssayUnreadable", {
  workspacePath: Schema.String,
  reason: Schema.String,
}) {}

export class AssaySaveRejected extends Schema.TaggedError<AssaySaveRejected>()(
  "AssaySaveRejected",
  {
    workspacePath: Schema.String,
    reason: Schema.String,
  },
) {}

export class SourceUnreadable extends Schema.TaggedError<SourceUnreadable>()("SourceUnreadable", {
  sourcePath: Schema.String,
  reason: Schema.String,
}) {}

export class FrameUnreadable extends Schema.TaggedError<FrameUnreadable>()("FrameUnreadable", {
  sourcePath: Schema.String,
  reason: Schema.String,
}) {}

export class HostUnavailable extends Schema.TaggedError<HostUnavailable>()("HostUnavailable", {
  reason: Schema.String,
}) {}

/**
 * The native module is missing, or it does not expose an operation this
 * product needs. It is a deployment fault, not a workspace fault.
 */
export class NativeUnavailable extends Schema.TaggedError<NativeUnavailable>()(
  "NativeUnavailable",
  {
    reason: Schema.String,
  },
) {}

export const InferenceStatusSchema = Schema.Struct({
  provider: Schema.Literals(["openrouter", "ollama"]),
  modelId: Schema.String,
  dimensions: Schema.Number,
  configured: Schema.Boolean,
});
export type InferenceStatus = typeof InferenceStatusSchema.Type;

export type FullstackApiError =
  | WorkspaceUnreadable
  | AssayUnreadable
  | AssaySaveRejected
  | SourceUnreadable
  | FrameUnreadable
  | HostUnavailable
  | AlignUnreadable
  | AlignSaveRejected
  | CropUnavailable
  | AnalysisUnavailable
  | TaskUnavailable
  | AnnotateUnavailable
  | NativeUnavailable;

/** A typed transport failure body. */
export const TransportErrorSchema = Schema.Struct({
  _tag: Schema.String,
  message: Schema.String,
});
export type TransportError = typeof TransportErrorSchema.Type;

/** Contrast window over raw frame samples. */
export const ContrastWindowSchema = Schema.Struct({
  min: Schema.Number,
  max: Schema.Number,
});
export type ContrastWindow = typeof ContrastWindowSchema.Type;

export const AlignGridStateSchema = Schema.Struct({
  enabled: Schema.Boolean,
  shape: Schema.Literals(["rect", "square", "hex"]),
  tx: Schema.Number,
  ty: Schema.Number,
  rotation: Schema.Number,
  spacingA: Schema.Number,
  spacingB: Schema.Number,
  patternWidth: Schema.Number,
  patternHeight: Schema.Number,
  opacity: Schema.Number,
});
export type AlignGridState = typeof AlignGridStateSchema.Type;

export const AlignPatternCoordSchema = Schema.Struct({
  i: Schema.Int,
  j: Schema.Int,
});
export type AlignPatternCoord = typeof AlignPatternCoordSchema.Type;

export const AlignDriftSchema = Schema.Struct({
  referenceTime: Schema.Int,
  interpolation: Schema.Literal("linear"),
  keyframes: Schema.mutable(
    Schema.Array(Schema.Struct({ time: Schema.Int, dx: Schema.Number, dy: Schema.Number })),
  ),
});
export type AlignDrift = typeof AlignDriftSchema.Type;

export const SavedAlignStateSchema = Schema.Struct({
  version: Schema.Int,
  workspacePath: Schema.String,
  pos: Schema.Int,
  grid: AlignGridStateSchema,
  excludedPatterns: Schema.Array(AlignPatternCoordSchema),
  drift: Schema.optional(AlignDriftSchema),
});
export type SavedAlignState = typeof SavedAlignStateSchema.Type;

export const DetectGridResultSchema = Schema.Struct({
  version: Schema.Int,
  enabled: Schema.Boolean,
  shape: Schema.String,
  tx: Schema.Number,
  ty: Schema.Number,
  rotation: Schema.Number,
  spacingA: Schema.Number,
  spacingB: Schema.Number,
  patternWidth: Schema.Number,
  patternHeight: Schema.Number,
  opacity: Schema.Number,
  count: Schema.Int,
  islands: Schema.Int,
  confidence: Schema.Number,
  residualPx: Schema.Number,
  csv: Schema.String,
  patterns: Schema.Array(
    Schema.Struct({
      roi: Schema.Int,
      i: Schema.Int,
      j: Schema.Int,
      x: Schema.Int,
      y: Schema.Int,
      w: Schema.Int,
      h: Schema.Int,
    }),
  ),
});
export type DetectGridResult = typeof DetectGridResultSchema.Type;

export const SaveBboxResultSchema = Schema.Struct({
  version: Schema.Int,
  pos: Schema.Int,
  bboxPath: Schema.String,
  alignPath: Schema.String,
  replacedExisting: Schema.Boolean,
});
export type SaveBboxResult = typeof SaveBboxResultSchema.Type;

export const CropPositionSchema = Schema.Struct({
  version: Schema.Int,
  pos: Schema.Int,
  roiPages: Schema.Int,
  skipped: Schema.Boolean,
  roiExists: Schema.Boolean,
});
export type CropPosition = typeof CropPositionSchema.Type;

export const CropStartResultSchema = Schema.Struct({
  disposition: Schema.String,
  requestId: Schema.String,
  status: Schema.String,
});
export type CropStartResult = typeof CropStartResultSchema.Type;

export const CropProgressSchema = Schema.Struct({
  completedPositions: Schema.Int,
  completedRois: Schema.Int,
  error: Schema.optional(Schema.NullOr(Schema.String)),
  message: Schema.optional(Schema.NullOr(Schema.String)),
  position: Schema.optional(Schema.NullOr(Schema.Int)),
  requestId: Schema.String,
  skippedPositions: Schema.Array(Schema.Int),
  status: Schema.String,
  totalPositions: Schema.Int,
  totalRois: Schema.Int,
});
export type CropProgress = typeof CropProgressSchema.Type;

export class AlignUnreadable extends Schema.TaggedError<AlignUnreadable>()("AlignUnreadable", {
  workspacePath: Schema.String,
  reason: Schema.String,
}) {}

export class AlignSaveRejected extends Schema.TaggedError<AlignSaveRejected>()(
  "AlignSaveRejected",
  { workspacePath: Schema.String, pos: Schema.Int, reason: Schema.String },
) {}

export class CropUnavailable extends Schema.TaggedError<CropUnavailable>()("CropUnavailable", {
  workspacePath: Schema.String,
  reason: Schema.String,
}) {}

export interface DetectGridInput {
  readonly source: SourceDescriptor;
  readonly frame: FrameIndex;
  readonly shape?: string | undefined;
  readonly patternWidth?: number | undefined;
  readonly patternHeight?: number | undefined;
  readonly minSpacing?: number | undefined;
  readonly maxSpacing?: number | undefined;
}

export interface SaveBboxInput {
  readonly workspacePath: string;
  readonly pos: number;
  readonly csv: string;
  readonly alignState: {
    readonly version?: number | undefined;
    readonly workspacePath?: string | undefined;
    readonly pos?: number | undefined;
    readonly grid: AlignGridState;
    readonly excludedPatterns: ReadonlyArray<AlignPatternCoord>;
    readonly drift?: AlignDrift | undefined;
  };
  readonly overwrite?: boolean | undefined;
}

export interface CropPositionInput {
  readonly workspacePath: string;
  readonly source: SourceDescriptor;
  readonly pos: number;
}

export interface CropRequest {
  readonly outputFormat?: string | undefined;
  readonly overwrite: boolean;
  readonly positions: ReadonlyArray<number>;
  readonly requestId: string;
  readonly source: SourceDescriptor;
  readonly workspacePath: string;
}

/** Optional bounded CSV reads for the selected trace. Downloads retain their full size. */
export const TRACE_PREVIEW_BYTES = 4 * 1024 * 1024;

export interface AnalysisFile {
  readonly kind: string;
  readonly fileName: string;
  readonly path: string;
  readonly csv?: string | undefined;
}

export type SamplePositions = Readonly<Record<string, readonly number[]>>;

// A Position shared by two samples would filter the same CSV for both.
export const sampleOwnsPosition = (positions: SamplePositions, sample: string, pos: number) => {
  const owners = Object.keys(positions).filter((folder) => positions[folder]?.includes(pos));
  return owners.length === 1 && owners[0] === sample;
};

export interface AnalysisProgress {
  /** Authorized canonical root used for the native publication's absolute paths. */
  readonly publishedWorkspace?: string;
  readonly samplePositions?: SamplePositions;
  readonly requestId: string;
  readonly status: string;
  readonly stage: string;
  readonly progress: number;
  readonly message?: string | null | undefined;
  readonly error?: string | null | undefined;
  readonly resultFiles: ReadonlyArray<AnalysisFile>;
}

export interface AnalysisManifest {
  readonly version: number;
  readonly workspacePath: string;
  readonly files: ReadonlyArray<AnalysisFile>;
}

export const ExcludedRoiSchema = Schema.Struct({
  sample: Schema.String.check(Schema.isPattern(/\S/)),
  pos: Schema.Number.check(Schema.isUint32()),
  roi: Schema.Number.check(Schema.isUint32()),
  reason: Schema.optional(Schema.String),
});
export type ExcludedRoi = typeof ExcludedRoiSchema.Type;

export const ExcludedRoisDocumentSchema = Schema.Struct({
  version: Schema.Literal(1),
  excluded: Schema.Array(ExcludedRoiSchema),
});
export type ExcludedRoisDocument = typeof ExcludedRoisDocumentSchema.Type;

export interface TaskWorkProgress {
  readonly completed: number;
  readonly total: number;
  readonly unit: string;
  readonly phase?: string | null | undefined;
  readonly message?: string | null | undefined;
  readonly updatedAtMs: number;
}

export interface TaskProgressSummary {
  readonly blocked: number;
  readonly cancellationRequested: number;
  readonly cancelled: number;
  readonly completed: number;
  readonly failed: number;
  readonly queued: number;
  readonly running: number;
  readonly total: number;
}

export interface TaskSummary {
  readonly activeStepKind?: string | null | undefined;
  readonly attention: string;
  readonly createdAtMs: number;
  readonly kind: string;
  readonly mutating: boolean;
  readonly progress: TaskProgressSummary;
  readonly status: string;
  readonly taskId: string;
  readonly updatedAtMs: number;
  readonly workProgress?: TaskWorkProgress | null | undefined;
  readonly workspaceId: string;
  readonly workspacePath: string;
}

export interface StepAttempt {
  readonly attemptId: string;
  readonly error?: { readonly code: string; readonly message: string } | null | undefined;
  readonly finishedAtMs?: number | null | undefined;
  readonly startedAtMs?: number | null | undefined;
  readonly status: string;
  readonly stepId: string;
  readonly taskId: string;
}

export interface StepDetail {
  readonly attempts: ReadonlyArray<StepAttempt>;
  readonly blockedBy: ReadonlyArray<{
    readonly error?: { readonly code: string; readonly message: string } | null | undefined;
    readonly status: string;
    readonly stepId: string;
    readonly stepKind: string;
  }>;
  readonly dependencies: ReadonlyArray<string>;
  readonly enqueueOrder: number;
  readonly status: string;
  readonly stepId: string;
  readonly stepKind: string;
  readonly taskId: string;
  readonly weight: number;
  readonly workProgress?: TaskWorkProgress | null | undefined;
  readonly workspaceId: string;
}

export interface TaskDetail {
  readonly task: TaskSummary;
  readonly steps: ReadonlyArray<StepDetail>;
}

export class AnalysisUnavailable extends Schema.TaggedError<AnalysisUnavailable>()(
  "AnalysisUnavailable",
  { workspacePath: Schema.String, reason: Schema.String },
) {}

export class TaskUnavailable extends Schema.TaggedError<TaskUnavailable>()("TaskUnavailable", {
  reason: Schema.String,
}) {}

export const MeasuredFrameSchema = Schema.Struct({
  run: Schema.String,
  sample: Schema.String,
  pos: FrameIndexValueSchema,
  roi: FrameIndexValueSchema,
  channel: FrameIndexValueSchema,
  time: FrameIndexValueSchema,
  z: Schema.Literal(0),
});
export type MeasuredFrame = typeof MeasuredFrameSchema.Type;

export interface RoiFrameIndex {
  readonly pos: number;
  readonly roi: number;
  readonly channel: number;
  readonly time: number;
  readonly z: number;
}

export interface RoiBox {
  readonly roi: number;
  readonly fileName: string;
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

export interface RoiPosition {
  readonly pos: number;
  readonly channels: ReadonlyArray<number>;
  readonly times: ReadonlyArray<number>;
  readonly zSlices: ReadonlyArray<number>;
  readonly rois: ReadonlyArray<RoiBox>;
}

export interface RoiWorkspaceScan {
  readonly version: number;
  readonly positions: ReadonlyArray<RoiPosition>;
}

export interface AnnotationLabel {
  readonly id: string;
  readonly name: string;
  readonly color: string;
}

export interface RoiFrameAnnotation {
  readonly classificationLabelId?: string | null | undefined;
  readonly maskPath?: string | null | undefined;
  readonly updatedAt?: string | null | undefined;
}

export interface LoadedRoiAnnotation {
  readonly annotation: RoiFrameAnnotation;
  readonly mask?:
    | {
        readonly width: number;
        readonly height: number;
        readonly format?: string | undefined;
        readonly bytes: Uint8Array;
      }
    | undefined;
}

export class AnnotateUnavailable extends Schema.TaggedError<AnnotateUnavailable>()(
  "AnnotateUnavailable",
  { workspacePath: Schema.String, reason: Schema.String },
) {}

export interface SmartSegmentPoint {
  readonly x: number;
  readonly y: number;
  readonly label: number;
}

export interface SmartSegmentResult {
  readonly version: number;
  readonly width: number;
  readonly height: number;
  readonly mask: Uint8Array;
}

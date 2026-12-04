import { Schema } from "effect";

const sampleSchema = Schema.Struct({
  name: Schema.String,
  /** Positions as the assay stores them, e.g. `"0-2"`. The core owns the encoding. */
  positions: Schema.String,
  segmentationChannel: Schema.NullOr(Schema.Int),
  signalChannels: Schema.Array(Schema.Int),
});

/**
 * What the page shows about one LiSCA workspace.
 *
 * It is a normalized subset of the native `openWorkspace` summary: the core
 * owns workspace layout, `assay.json` parsing, and stage detection, and the
 * adapter only renames optionals. No DTO from `protocol::generated` is copied
 * here.
 */
export const WorkspaceReportSchema = Schema.Struct({
  /** Absolute workspace path the core opened. */
  workspacePath: Schema.String,
  /** `source`, `assay`, `aligned`, `cropped`, `annotated`, or `analyzed`. */
  stage: Schema.String,
  assayType: Schema.NullOr(Schema.String),
  assayName: Schema.NullOr(Schema.String),
  /** Why `assay.json` could only be read partly, when the core says so. */
  assayError: Schema.NullOr(Schema.String),
  intervalSeconds: Schema.NullOr(Schema.Number),
  samples: Schema.Array(sampleSchema),
  sourceKind: Schema.NullOr(Schema.String),
  sourcePath: Schema.NullOr(Schema.String),
  /** Positions alignment saved bounding boxes for. */
  alignedPositions: Schema.Array(Schema.Int),
  /** Positions with saved ROIs. */
  roiPositions: Schema.Array(Schema.Int),
  roiCount: Schema.Int,
  hasAnnotations: Schema.Boolean,
  hasAnalysis: Schema.Boolean,
});

export type WorkspaceReport = typeof WorkspaceReportSchema.Type;

/** A frame the native core loaded: `pixels` is row-major `u16` samples. */
export interface LoadedFrame {
  readonly width: number;
  readonly height: number;
  readonly contrastMin: number;
  readonly contrastMax: number;
  readonly pixels: Uint16Array;
}

/** Where a frame comes from, as `@lisca/native` describes a source. */
export interface NativeSource {
  readonly kind: string;
  readonly path: string;
  readonly subfolderTemplate?: string | undefined;
  readonly filenameTemplate?: string | undefined;
}

/**
 * One frame index value. The core stores these as `u32`, so every field must
 * be a safe integer in `0..=4294967295`; `Schema.Int` already rejects `NaN`,
 * `Infinity`, and unsafe values.
 */
export const FrameIndexValueSchema = Schema.Int.check(
  Schema.isGreaterThanOrEqualTo(0),
  Schema.isLessThanOrEqualTo(4_294_967_295),
);

/** One frame in an acquisition. */
export const FrameIndexSchema = Schema.Struct({
  pos: FrameIndexValueSchema,
  channel: FrameIndexValueSchema,
  time: FrameIndexValueSchema,
  z: FrameIndexValueSchema,
});

export type FrameIndex = typeof FrameIndexSchema.Type;

/**
 * The workspace could not be read by the native core.
 *
 * `reason` is already made readable for a person: the adapter keeps the
 * core's stable error code and message and never forwards a panic or a stack.
 */
export class WorkspaceUnreadable extends Schema.TaggedError<WorkspaceUnreadable>()(
  "WorkspaceUnreadable",
  {
    workspacePath: Schema.String,
    reason: Schema.String,
  },
) {}

/**
 * The native module is missing or does not expose an operation this slice
 * needs. It is a deployment fault, not a workspace fault.
 */
export class NativeUnavailable extends Schema.TaggedError<NativeUnavailable>()(
  "NativeUnavailable",
  {
    reason: Schema.String,
  },
) {}

/** A frame could not be loaded from its source. */
export class FrameUnreadable extends Schema.TaggedError<FrameUnreadable>()("FrameUnreadable", {
  sourcePath: Schema.String,
  reason: Schema.String,
}) {}

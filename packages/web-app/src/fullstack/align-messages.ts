import { UiSchema } from "@effect/ui";
import { Schema } from "effect";
import { FullstackRoute } from "./routes";

import {
  AlignGridStateSchema,
  CropProgressSchema,
  DetectGridResultSchema,
  SaveBboxResultSchema,
} from "./types";

export const AlignCropTarget = Schema.Struct({ pos: Schema.Int, roiExists: Schema.Boolean });

export const AlignMessage = UiSchema.TaggedEnum({
  PageRequested: { route: FullstackRoute },
  LeaveFinished: {},
  PendingCancelled: {},
  SkipSaveRequested: {},
  FrameLoaded: { frame: Schema.Unknown },
  FrameFailed: { reason: Schema.String },
  ContrastChanged: {
    contrast: Schema.NullOr(Schema.Struct({ min: Schema.Number, max: Schema.Number })),
  },
  ContrastLocked: { locked: Schema.Boolean },
  GridChanged: { grid: Schema.Unknown },
  DetectRequested: { shape: Schema.NullOr(Schema.String) },
  Detected: { result: DetectGridResultSchema },
  DetectFailed: { reason: Schema.String },
  ExcludedPatternsChanged: { patterns: Schema.Array(Schema.Unknown) },
  DriftChanged: { drift: Schema.NullOr(Schema.Unknown) },
  GridDriftChanged: { grid: Schema.Unknown, drift: Schema.NullOr(Schema.Unknown) },
  SetKeyframe: {},
  SetReference: {},
  ClearKeyframe: {},
  ClearDrift: {},
  ToolChanged: { mode: Schema.String },
  SpacingZoomLocked: { locked: Schema.Boolean },
  PatternZoomLocked: { locked: Schema.Boolean },
  ManualExclusionChanged: { enabled: Schema.Boolean },
  SaveRequested: {},
  SavedBbox: { result: SaveBboxResultSchema },
  SaveFailed: { reason: Schema.String },
  CropInspectRequested: {},
  CropInspected: { positions: Schema.Array(AlignCropTarget) },
  CropUnaligned: { positions: Schema.Array(Schema.Int) },
  CropGoToUnaligned: {},
  CropInspectFailed: { reason: Schema.String },
  CropStartRequested: { decision: Schema.Literals(["start", "skip", "overwrite"]) },
  CropStarted: { submittedId: Schema.String, requestId: Schema.String },
  CropStartFailed: { submittedId: Schema.String, reason: Schema.String },
  CropProgressed: { progress: CropProgressSchema },
  CropProgressFailed: { requestId: Schema.String, reason: Schema.String },
  CropCancelRequested: {},
  CropMissing: { requestId: Schema.String },
  RequestVariationExclude: {},
  VariationPreviewReady: { preview: Schema.Unknown, threshold: Schema.Number },
  VariationPreviewFailed: { reason: Schema.String },
  SetVariationThreshold: { threshold: Schema.Number },
  ApplyVariationExclude: {},
  CancelVariationExclude: {},
  Notice: { text: Schema.String },
  PositionChanged: { pos: Schema.Number, templateGrid: Schema.optional(AlignGridStateSchema) },
  ChannelChanged: { channel: Schema.Number },
  TimeChanged: { time: Schema.Number },
  ZChanged: { z: Schema.Number },
});
export type AlignMessage = typeof AlignMessage.Type;

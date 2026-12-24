import { UiSchema } from "@effect/ui";
import { Schema } from "effect";
import { FullstackRoute } from "./routes";

export const AnnotationModeSchema = Schema.Literals(["classification", "segmentation"]);
export const ComparisonColumnsSchema = Schema.Literals([4, 5]);
export const AnnotationToolSchema = Schema.Literals([
  "brush",
  "brush-erase",
  "lasso",
  "lasso-erase",
  "smart",
  "smart-erase",
  "magnifier",
]);
export const AnnotationSelectionSchema = Schema.Struct({
  pos: Schema.Number,
  roi: Schema.Number,
  channel: Schema.Number,
  time: Schema.Number,
  z: Schema.Number,
});
export const AnnotationSnapshotSchema = Schema.Struct({
  classificationLabelId: Schema.NullOr(Schema.String),
  mask: Schema.Uint8ArrayFromBase64,
});
export const PendingAnnotationNavigation = Schema.Union([
  Schema.Struct({
    kind: Schema.Literal("frame"),
    frame: AnnotationSelectionSchema,
    openEditor: Schema.optional(Schema.Boolean),
  }),
  Schema.Struct({ kind: Schema.Literal("page"), route: FullstackRoute }),
  Schema.Struct({ kind: Schema.Literal("analyze") }),
]);

export const AnnotateMessage = UiSchema.TaggedEnum({
  SelectionChanged: {
    ...AnnotationSelectionSchema.fields,
    openEditor: Schema.optional(Schema.Boolean),
  },
  ComparisonToggled: { pressed: Schema.Boolean },
  ComparisonSizeChanged: { columns: ComparisonColumnsSchema },
  ComparisonPageChanged: { page: Schema.Number },
  ComparisonLoaded: { key: Schema.String, tiles: Schema.Array(Schema.Unknown) },
  PageRequested: { route: FullstackRoute },
  NavigationCancelled: {},
  LeaveWithoutSaving: {},
  LeaveFinished: {},
  FrameLoaded: { frame: Schema.Unknown },
  AnnotationLoaded: { annotation: Schema.Unknown, mask: Schema.Unknown },
  LoadFailed: { reason: Schema.String },
  MaskCommitted: { mask: Schema.Unknown },
  AnnotationCommitted: AnnotationSnapshotSchema.fields,
  Undo: {},
  Redo: {},
  Discard: {},
  SetMode: { mode: AnnotationModeSchema },
  SetTool: { tool: AnnotationToolSchema },
  SetBrush: { size: Schema.Number },
  SetOpacity: { opacity: Schema.Number },
  SetContrast: {
    contrast: Schema.NullOr(Schema.Struct({ min: Schema.Number, max: Schema.Number })),
    lock: Schema.Boolean,
  },
  SetContrastLocked: { locked: Schema.Boolean },
  SetActiveLabel: { labelId: Schema.NullOr(Schema.String) },
  LabelDialogChanged: { open: Schema.Boolean },
  SaveLabelsRequested: { labels: Schema.Array(Schema.Unknown) },
  LabelsSaved: { labels: Schema.Array(Schema.Unknown) },
  LabelsFailed: { reason: Schema.String },
  RequestedAnalysis: {},
  SucceededStartAnalysis: {},
  FailedStartAnalysis: { reason: Schema.String },
  SaveRequested: {},
  AnnotationSaved: {},
  AnnotationFailed: { reason: Schema.String },
  Notice: { text: Schema.String },
  SmartPromptClicked: { x: Schema.Number, y: Schema.Number, negative: Schema.Boolean },
  SmartPromptCleared: {},
  SmartSegmentReady: { width: Schema.Number, height: Schema.Number, mask: Schema.Unknown },
  SmartSegmentFailed: { reason: Schema.String },
});
export type AnnotateMessage = typeof AnnotateMessage.Type;

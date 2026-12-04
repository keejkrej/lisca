import { UiSchema } from "@effect/ui";
import { Schema } from "effect";

export const AnnotateMessage = UiSchema.TaggedEnum({
  SelectionChanged: {
    pos: Schema.Number,
    roi: Schema.Number,
    channel: Schema.Number,
    time: Schema.Number,
    z: Schema.Number,
  },
  FrameLoaded: { frame: Schema.Unknown },
  AnnotationLoaded: { annotation: Schema.Unknown, mask: Schema.Unknown },
  LoadFailed: { reason: Schema.String },
  MaskCommitted: { mask: Schema.Unknown },
  Undo: {},
  SetTool: { tool: Schema.String },
  SetBrush: { size: Schema.Number },
  SetOpacity: { opacity: Schema.Number },
  SetActiveLabel: { labelId: Schema.NullOr(Schema.String) },
  LabelNameChanged: { value: Schema.String },
  AddLabelRequested: {},
  DeleteLabelRequested: { labelId: Schema.String },
  LabelsSaved: { labels: Schema.Array(Schema.Unknown) },
  LabelsFailed: { reason: Schema.String },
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

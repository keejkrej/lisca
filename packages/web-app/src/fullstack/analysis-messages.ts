import { UiSchema } from "@effect/ui";
import { RESULT_PLOT_SECTIONS } from "@lisca/analysis";
import { Schema } from "effect";

export const AnalysisMessage = UiSchema.TaggedEnum({
  Progressed: { progress: Schema.Unknown },
  ProgressFailed: { reason: Schema.String },
  ResultSectionSelected: { section: Schema.Literals(RESULT_PLOT_SECTIONS) },
  ExportPdfRequested: {},
  ExportPdfFinished: { notice: Schema.String },
  ExcludedRoisLoaded: { document: Schema.Unknown },
  ExcludedRoisFailed: { reason: Schema.String },
  InspectorSampleSelected: { sample: Schema.String },
  InspectorPosChanged: { pos: Schema.Number },
  InspectorRoiChanged: { roi: Schema.Number },
  ToggleInspectorRoiExclusion: {},
  IncludeRoiRequested: { sample: Schema.String, pos: Schema.Number, roi: Schema.Number },
  UnclippedYToggled: {},
  Notice: { text: Schema.String },
});
export type AnalysisMessage = typeof AnalysisMessage.Type;

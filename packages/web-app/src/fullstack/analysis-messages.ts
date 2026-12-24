import { UiSchema } from "@effect/ui";
import { RESULT_PLOT_SECTIONS } from "@lisca/analysis";
import { Schema } from "effect";
import { ExcludedRoisDocumentSchema } from "./types";

export const AnalysisMessage = UiSchema.TaggedEnum({
  Progressed: { progress: Schema.Unknown },
  ProgressFailed: { reason: Schema.String },
  ResultSectionSelected: { section: Schema.Literals(RESULT_PLOT_SECTIONS) },
  ExportPdfRequested: {},
  ExportPdfFinished: { notice: Schema.String },
  ExcludedRoisLoaded: { workspacePath: Schema.String, document: ExcludedRoisDocumentSchema },
  ExcludedRoisFailed: { reason: Schema.String },
  InspectorSampleSelected: { sample: Schema.String },
  InspectorPosChanged: { pos: Schema.String },
  InspectorRoiChanged: { roi: Schema.String },
  ToggleInspectorRoiExclusion: {},
  IncludeRoiRequested: { sample: Schema.String, pos: Schema.Number, roi: Schema.Number },
  UnclippedYToggled: {},
  Notice: { text: Schema.String },
});
export type AnalysisMessage = typeof AnalysisMessage.Type;

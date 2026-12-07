import { UiSchema } from "@effect/ui";
import { RESULT_PLOT_SECTIONS } from "@lisca/analysis";
import { Schema } from "effect";

export const AnalysisMessage = UiSchema.TaggedEnum({
  StartRequested: {},
  Started: { progress: Schema.Unknown },
  StartFailed: { reason: Schema.String },
  Progressed: { progress: Schema.Unknown },
  ProgressFailed: { reason: Schema.String },
  TasksLoaded: { tasks: Schema.Array(Schema.Unknown) },
  TasksFailed: { reason: Schema.String },
  TaskCommandRequested: { command: Schema.String, id: Schema.String },
  TaskCommandDone: { detail: Schema.Unknown },
  TaskCommandFailed: { reason: Schema.String },
  SelectedTask: { taskId: Schema.String },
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

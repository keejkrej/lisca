import { UiSchema } from "@effect/ui";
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
  Notice: { text: Schema.String },
});
export type AnalysisMessage = typeof AnalysisMessage.Type;

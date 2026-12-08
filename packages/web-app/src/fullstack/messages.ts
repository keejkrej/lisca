import { UiSchema } from "@effect/ui";
import { Schema } from "effect";

import { FullstackRoute } from "./routes";
import { AssayDocumentSchema } from "./types";

export const PickerModeSchema = Schema.Literals(["workspace", "folder", "nd2_file", "czi_file"]);
export type PickerMode = typeof PickerModeSchema.Type;

export const MetadataMessage = UiSchema.TaggedEnum({
  ChangedName: { value: Schema.String },
  ChangedInterval: { value: Schema.String },
  ChangedIntervalUnit: { value: Schema.String },
  IntervalMenuChanged: { open: Schema.Boolean },
  ChangedSegmentationChannel: { value: Schema.String },
  ChangedSignalChannel: { value: Schema.String },
  ChangedSkipSegment: { checked: Schema.Boolean },
  ChangedMinGradient: { value: Schema.String },
  ChangedBoxSize: { value: Schema.String },
  ChangedPiIntensityThreshold: { value: Schema.String },

  AddedSample: {},
  RemovedSample: { id: Schema.String },
  ChangedSampleName: { id: Schema.String, value: Schema.String },
  ChangedSamplePositions: { id: Schema.String, positions: Schema.String },
  ChangedSampleSegmentation: { id: Schema.String, value: Schema.String },
  ChangedSampleSignal: { id: Schema.String, value: Schema.String },

  OpenedPicker: { mode: PickerModeSchema },
  ClosedPicker: {},
  PickedDirectory: { path: Schema.String },
  PickedSourceFile: { path: Schema.String },
  ClosedFolderTemplate: {},
  ConfirmedFolderTemplate: {
    path: Schema.String,
    subfolderTemplate: Schema.String,
    filenameTemplate: Schema.String,
  },

  RequestedSave: {},
  ContinueToAlignRequested: {},
  OverwriteRequired: { workspacePath: Schema.String, json: Schema.String },
  ConfirmedOverwrite: {},
  CancelledOverwrite: {},
  SavedAssay: { document: AssayDocumentSchema },
  FailedSave: { reason: Schema.String },
  LeaveRequested: { route: FullstackRoute },
  LeaveCancelled: {},
  LeaveWithoutSaving: {},
  LeaveFinished: {},
});
export type MetadataMessage = typeof MetadataMessage.Type;

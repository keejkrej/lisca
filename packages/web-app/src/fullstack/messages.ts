import { UiSchema } from "@effect/ui";
import { Schema } from "effect";

import { HostDirectorySchema, HostEntrySchema } from "./types";

export const PickerModeSchema = Schema.Literals(["workspace", "folder", "nd2_file", "czi_file"]);
export type PickerMode = typeof PickerModeSchema.Type;

export const MetadataMessage = UiSchema.TaggedEnum({
  ChangedName: { value: Schema.String },
  ChangedAssayType: { value: Schema.String },
  ChangedDataSourcePath: { value: Schema.String },
  ChangedWorkspacePath: { value: Schema.String },
  ChangedInterval: { value: Schema.String },
  ChangedIntervalUnit: { value: Schema.String },
  ChangedSegmentationChannel: { value: Schema.String },
  ChangedSignalChannel: { value: Schema.String },
  ChangedSkipSegment: { checked: Schema.Boolean },
  ChangedMinGradient: { value: Schema.String },
  ChangedBoxSize: { value: Schema.String },

  AddedSample: {},
  RemovedSample: { id: Schema.String },
  ChangedSampleName: { id: Schema.String, value: Schema.String },
  ChangedSamplePositions: { id: Schema.String, positions: Schema.String },
  ChangedSampleSegmentation: { id: Schema.String, value: Schema.String },
  ChangedSampleSignal: { id: Schema.String, value: Schema.String },

  OpenedPicker: { mode: PickerModeSchema },
  ClosedPicker: {},
  DirectoryRequested: { path: Schema.NullOr(Schema.String) },
  DirectoryListed: { directory: HostDirectorySchema },
  DirectoryFailed: { reason: Schema.String },
  PickerEntryClicked: { entry: HostEntrySchema },
  PickerFolderConfirmed: {},
  ChangedNewFolderName: { value: Schema.String },
  NewFolderRequested: {},
  DirectoryCreated: { path: Schema.String },

  RequestedSave: {},
  SavedAssay: { path: Schema.String },
  FailedSave: { reason: Schema.String },
  ResetForm: {},
  WorkspaceWatched: {},
});
export type MetadataMessage = typeof MetadataMessage.Type;

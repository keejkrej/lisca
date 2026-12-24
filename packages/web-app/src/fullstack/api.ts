import { Context, type Effect } from "effect";

import type {
  AssayDocument,
  AssaySaveRejected,
  CreateDirectoryResult,
  FrameIndex,
  FrameUnreadable,
  HostDirectory,
  HostUnavailable,
  InferenceStatus,
  LoadedFrame,
  NativeUnavailable,
  SaveAssayResult,
  SourceDescriptor,
  SourceInspection,
  SourceUnreadable,
  WorkspaceOverview,
  WorkspaceUnreadable,
  AssayUnreadable,
  AlignUnreadable,
  AlignSaveRejected,
  CropUnavailable,
  AlignGridState,
  AlignDrift,
  AlignPatternCoord,
  SavedAlignState,
  DetectGridResult,
  SaveBboxResult,
  CropPosition,
  CropStartResult,
  CropProgress,
  DetectGridInput,
  SaveBboxInput,
  CropPositionInput,
  CropRequest,
  AnalysisUnavailable,
  TaskUnavailable,
  AnalysisProgress,
  AnalysisManifest,
  ExcludedRoisDocument,
  TaskSummary,
  TaskDetail,
  StepDetail,
  AnnotateUnavailable,
  RoiWorkspaceScan,
  AnnotationLabel,
  RoiFrameIndex,
  LoadedRoiAnnotation,
  RoiFrameAnnotation,
  SmartSegmentPoint,
  SmartSegmentResult,
} from "./types";

/**
 * The one seam between the product components and a host.
 *
 * The Bun host implements it with `@lisca/native` and Bun's own filesystem
 * code. The browser implements the same methods with the `${API_PREFIX}`
 * JSON and binary transport. Components never know which one they have, so
 * the serialized server state hydrates into the same tree.
 */
export class FullstackApi extends Context.Service<
  FullstackApi,
  {
    readonly readInferenceStatus: () => Effect.Effect<InferenceStatus, NativeUnavailable>;
    readonly readWorkspace: (
      workspacePath: string,
    ) => Effect.Effect<WorkspaceOverview, WorkspaceUnreadable | NativeUnavailable>;
    readonly readAssayDocument: (
      workspacePath: string,
    ) => Effect.Effect<AssayDocument, AssayUnreadable | NativeUnavailable>;
    readonly saveAssayDocument: (
      workspacePath: string,
      json: string,
    ) => Effect.Effect<SaveAssayResult, AssaySaveRejected | NativeUnavailable>;
    readonly inspectSource: (
      source: SourceDescriptor,
    ) => Effect.Effect<SourceInspection, SourceUnreadable | NativeUnavailable>;
    readonly listDirectory: (path: string | null) => Effect.Effect<HostDirectory, HostUnavailable>;
    readonly createDirectory: (
      parentPath: string,
      name: string,
    ) => Effect.Effect<CreateDirectoryResult, HostUnavailable>;
    readonly loadFrame: (
      source: SourceDescriptor,
      frame: FrameIndex,
    ) => Effect.Effect<LoadedFrame, FrameUnreadable | NativeUnavailable>;
    readonly listSavedBboxPositions: (
      workspacePath: string,
    ) => Effect.Effect<ReadonlyArray<number>, AlignUnreadable | NativeUnavailable>;
    readonly loadAlignState: (
      workspacePath: string,
      pos: number,
    ) => Effect.Effect<SavedAlignState | null, AlignUnreadable | NativeUnavailable>;
    readonly detectGrid: (
      input: DetectGridInput,
    ) => Effect.Effect<DetectGridResult, AlignUnreadable | NativeUnavailable>;
    readonly saveBbox: (
      input: SaveBboxInput,
    ) => Effect.Effect<SaveBboxResult, AlignSaveRejected | NativeUnavailable>;
    readonly inspectCropPosition: (
      input: CropPositionInput,
    ) => Effect.Effect<CropPosition, CropUnavailable | NativeUnavailable>;
    readonly startCrop: (
      input: CropRequest,
    ) => Effect.Effect<CropStartResult, CropUnavailable | NativeUnavailable>;
    readonly cropProgress: (
      requestId: string,
    ) => Effect.Effect<CropProgress | null, CropUnavailable | NativeUnavailable>;
    readonly cropLatest: (
      workspacePath: string,
    ) => Effect.Effect<CropProgress | null, CropUnavailable | NativeUnavailable>;
    readonly cancelCrop: (
      requestId: string,
    ) => Effect.Effect<CropProgress | null, CropUnavailable | NativeUnavailable>;
    readonly startAnalysis: (
      workspacePath: string,
      requestId: string,
    ) => Effect.Effect<AnalysisProgress, AnalysisUnavailable | NativeUnavailable>;
    readonly analysisProgress: (
      requestId: string,
    ) => Effect.Effect<AnalysisProgress | null, AnalysisUnavailable | NativeUnavailable>;
    readonly analysisLatest: (
      workspacePath: string,
    ) => Effect.Effect<AnalysisProgress | null, AnalysisUnavailable | NativeUnavailable>;
    readonly analysisResults: (
      workspacePath: string,
    ) => Effect.Effect<AnalysisProgress | null, AnalysisUnavailable | NativeUnavailable>;
    readonly analysisManifest: (
      workspacePath: string,
    ) => Effect.Effect<AnalysisManifest, AnalysisUnavailable | NativeUnavailable>;
    readonly readTraceTable: (
      workspacePath: string,
      run: string,
      path: string,
    ) => Effect.Effect<string, AnalysisUnavailable | NativeUnavailable>;
    readonly readExcludedRois: (
      workspacePath: string,
    ) => Effect.Effect<ExcludedRoisDocument, AnalysisUnavailable | NativeUnavailable>;
    readonly saveExcludedRois: (
      workspacePath: string,
      document: ExcludedRoisDocument,
      expected?: ExcludedRoisDocument,
    ) => Effect.Effect<ExcludedRoisDocument, AnalysisUnavailable | NativeUnavailable>;
    readonly listTasks: () => Effect.Effect<
      ReadonlyArray<TaskSummary>,
      TaskUnavailable | NativeUnavailable
    >;
    readonly task: (
      taskId: string,
    ) => Effect.Effect<TaskDetail, TaskUnavailable | NativeUnavailable>;
    readonly step: (
      stepId: string,
    ) => Effect.Effect<StepDetail, TaskUnavailable | NativeUnavailable>;
    readonly cancelTask: (
      taskId: string,
    ) => Effect.Effect<TaskDetail, TaskUnavailable | NativeUnavailable>;
    readonly dismissTask: (
      taskId: string,
    ) => Effect.Effect<TaskDetail, TaskUnavailable | NativeUnavailable>;
    readonly cancelStep: (
      stepId: string,
    ) => Effect.Effect<TaskDetail, TaskUnavailable | NativeUnavailable>;
    readonly retryStep: (
      stepId: string,
    ) => Effect.Effect<TaskDetail, TaskUnavailable | NativeUnavailable>;
    readonly scanRoiWorkspace: (
      workspacePath: string,
    ) => Effect.Effect<RoiWorkspaceScan, AnnotateUnavailable | NativeUnavailable>;
    readonly listAnnotationLabels: (
      workspacePath: string,
    ) => Effect.Effect<ReadonlyArray<AnnotationLabel>, AnnotateUnavailable | NativeUnavailable>;
    readonly saveAnnotationLabels: (
      workspacePath: string,
      labels: ReadonlyArray<AnnotationLabel>,
    ) => Effect.Effect<ReadonlyArray<AnnotationLabel>, AnnotateUnavailable | NativeUnavailable>;
    readonly loadRoiFrame: (
      workspacePath: string,
      frame: RoiFrameIndex,
    ) => Effect.Effect<LoadedFrame, FrameUnreadable | NativeUnavailable>;
    readonly loadRoiAnnotation: (
      workspacePath: string,
      frame: RoiFrameIndex,
    ) => Effect.Effect<LoadedRoiAnnotation, AnnotateUnavailable | NativeUnavailable>;
    readonly saveRoiAnnotation: (
      workspacePath: string,
      frame: RoiFrameIndex,
      annotation: {
        readonly classificationLabelId?: string | undefined;
        readonly mask?:
          | {
              readonly width: number;
              readonly height: number;
              readonly format?: string | undefined;
              readonly bytes: Uint8Array;
            }
          | undefined;
      },
    ) => Effect.Effect<RoiFrameAnnotation, AnnotateUnavailable | NativeUnavailable>;
    readonly smartSegment: (
      workspacePath: string,
      frame: RoiFrameIndex,
      points: ReadonlyArray<SmartSegmentPoint>,
      contrast?: { readonly min: number; readonly max: number } | undefined,
    ) => Effect.Effect<SmartSegmentResult, AnnotateUnavailable | NativeUnavailable>;
  }
>()("fullstack/FullstackApi") {}

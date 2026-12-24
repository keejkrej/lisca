import { readTraceTable } from "@lisca/client/trace-table";
import { Context, Effect, Layer, Schema } from "effect";
import { HttpClient, HttpClientRequest, HttpClientResponse } from "effect/http";

import { FullstackApi } from "./api";
import { decodeFrameEffect, encodeFrame } from "./frame-bytes";
import { base64ToBytes, bytesToBase64 } from "./base64";
import { API_PREFIX } from "./routes";
import {
  AssayDocumentSchema,
  AssaySaveRejected,
  AssayUnreadable,
  CreateDirectoryResultSchema,
  FrameUnreadable,
  HostDirectorySchema,
  HostUnavailable,
  InferenceStatusSchema,
  NativeUnavailable,
  SaveAssayResultSchema,
  SourceInspectionSchema,
  SourceUnreadable,
  TransportErrorSchema,
  WorkspaceOverviewSchema,
  WorkspaceUnreadable,
  AlignUnreadable,
  AlignSaveRejected,
  CropUnavailable,
  AlignGridStateSchema,
  AlignPatternCoordSchema,
  AlignDriftSchema,
  SavedAlignStateSchema,
  DetectGridResultSchema,
  SaveBboxResultSchema,
  CropPositionSchema,
  CropStartResultSchema,
  CropProgressSchema,
  type DetectGridInput,
  type SaveBboxInput,
  type CropPositionInput,
  type CropRequest,
  AnalysisUnavailable,
  TaskUnavailable,
  type AnalysisProgress,
  type AnalysisManifest,
  ExcludedRoisDocumentSchema,
  type ExcludedRoisDocument,
  type TaskSummary,
  type TaskDetail,
  type StepDetail,
  AnnotateUnavailable,
  type RoiWorkspaceScan,
  type AnnotationLabel,
  type RoiFrameIndex,
  type RoiFrameAnnotation,
  type LoadedRoiAnnotation,
  type SmartSegmentPoint,
  type SmartSegmentResult,
} from "./types";

const frameParams = (source: {
  readonly kind: string;
  readonly path: string;
  readonly subfolderTemplate?: string | undefined;
  readonly filenameTemplate?: string | undefined;
  readonly pos?: number;
  readonly channel?: number;
  readonly time?: number;
  readonly z?: number;
}): Record<string, string> => ({
  kind: source.kind,
  path: source.path,
  ...(source.subfolderTemplate === undefined
    ? {}
    : { subfolderTemplate: source.subfolderTemplate }),
  ...(source.filenameTemplate === undefined ? {} : { filenameTemplate: source.filenameTemplate }),
  pos: String(source.pos ?? 0),
  channel: String(source.channel ?? 0),
  time: String(source.time ?? 0),
  z: String(source.z ?? 0),
});

const errorMessage = (response: HttpClientResponse.HttpClientResponse, fallback: string) =>
  HttpClientResponse.schemaBodyJson(TransportErrorSchema)(response).pipe(
    Effect.map((body) => body.message),
    Effect.catch(() => Effect.succeed(`${fallback} (status ${response.status}).`)),
  );

/**
 * The browser adapter: every product method over the host's own
 * `${API_PREFIX}/*` JSON and binary endpoints.
 */
type HostApi = Context.Service.Shape<typeof FullstackApi>;

export const layerFullstackHttp = (
  baseUrl = "",
): Layer.Layer<FullstackApi, never, HttpClient.HttpClient> =>
  Layer.effect(
    FullstackApi,
    Effect.map(HttpClient.HttpClient, (client) => {
      const base = baseUrl.replace(/\/+$/, "");
      const http =
        base === ""
          ? client
          : client.pipe(HttpClient.mapRequestInput(HttpClientRequest.prependUrl(base)));

      const get = (path: string, urlParams?: Record<string, string>) =>
        http.get(path, urlParams === undefined ? undefined : { urlParams });

      const readInferenceStatus: HostApi["readInferenceStatus"] = () =>
        get(`${API_PREFIX}/inference/health`).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(InferenceStatusSchema)(response)
              : Effect.fail(new Error("Inference status unavailable")),
          ),
          Effect.mapError(
            () => new NativeUnavailable({ reason: "The inference status could not be read." }),
          ),
        );

      const readWorkspace: HostApi["readWorkspace"] = (workspacePath) =>
        get(`${API_PREFIX}/workspace`, { workspace: workspacePath })
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(WorkspaceOverviewSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new WorkspaceUnreadable({
                          workspacePath,
                          reason: "The workspace service returned an unreadable report.",
                        }),
                    ),
                  )
                : errorMessage(response, "The workspace service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new WorkspaceUnreadable({ workspacePath, reason })),
                    ),
                  ),
            ),
          )
          .pipe(
            Effect.mapError((cause) =>
              cause instanceof WorkspaceUnreadable
                ? cause
                : new WorkspaceUnreadable({
                    workspacePath,
                    reason: "The workspace service is unreachable.",
                  }),
            ),
          );

      const readAssayDocument: HostApi["readAssayDocument"] = (workspacePath) =>
        get(`${API_PREFIX}/assay`, { workspace: workspacePath })
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(AssayDocumentSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new AssayUnreadable({
                          workspacePath,
                          reason: "The assay service returned an unreadable document.",
                        }),
                    ),
                  )
                : errorMessage(response, "The assay service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new AssayUnreadable({ workspacePath, reason })),
                    ),
                  ),
            ),
          )
          .pipe(
            Effect.mapError((cause) =>
              cause instanceof AssayUnreadable
                ? cause
                : new AssayUnreadable({
                    workspacePath,
                    reason: "The assay service is unreachable.",
                  }),
            ),
          );

      const saveAssayDocument: HostApi["saveAssayDocument"] = (workspacePath, json) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/assay`).pipe(
              HttpClientRequest.bodyJsonUnsafe({ workspacePath, json }),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(SaveAssayResultSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new AssaySaveRejected({
                          workspacePath,
                          reason: "The assay service returned an unreadable save result.",
                        }),
                    ),
                  )
                : errorMessage(response, "The assay service rejected the save").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new AssaySaveRejected({ workspacePath, reason })),
                    ),
                  ),
            ),
          )
          .pipe(
            Effect.mapError((cause) =>
              cause instanceof AssaySaveRejected
                ? cause
                : new AssaySaveRejected({
                    workspacePath,
                    reason: "The assay service is unreachable.",
                  }),
            ),
          );

      const inspectSource: HostApi["inspectSource"] = (source) =>
        get(
          `${API_PREFIX}/source`,
          frameParams({
            kind: source.kind,
            path: source.path,
            ...(source.subfolderTemplate === undefined
              ? {}
              : { subfolderTemplate: source.subfolderTemplate }),
            ...(source.filenameTemplate === undefined
              ? {}
              : { filenameTemplate: source.filenameTemplate }),
          }),
        )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(SourceInspectionSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new SourceUnreadable({
                          sourcePath: source.path,
                          reason: "The source service returned an unreadable scan.",
                        }),
                    ),
                  )
                : errorMessage(response, "The source service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new SourceUnreadable({ sourcePath: source.path, reason })),
                    ),
                  ),
            ),
          )
          .pipe(
            Effect.mapError((cause) =>
              cause instanceof SourceUnreadable
                ? cause
                : new SourceUnreadable({
                    sourcePath: source.path,
                    reason: "The source service is unreachable.",
                  }),
            ),
          );

      const listDirectory: HostApi["listDirectory"] = (path) =>
        get(`${API_PREFIX}/host/list`, path === null ? {} : { path })
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(HostDirectorySchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new HostUnavailable({ reason: "The host returned an unreadable folder." }),
                    ),
                  )
                : errorMessage(response, "The host could not list the folder").pipe(
                    Effect.flatMap((reason) => Effect.fail(new HostUnavailable({ reason }))),
                  ),
            ),
          )
          .pipe(
            Effect.mapError((cause) =>
              cause instanceof HostUnavailable
                ? cause
                : new HostUnavailable({ reason: "The host is unreachable." }),
            ),
          );

      const createDirectory: HostApi["createDirectory"] = (parentPath, name) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/host/create`).pipe(
              HttpClientRequest.bodyJsonUnsafe({ parentPath, name }),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(CreateDirectoryResultSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new HostUnavailable({
                          reason: "The host returned an unreadable folder result.",
                        }),
                    ),
                  )
                : errorMessage(response, "The host could not create the folder").pipe(
                    Effect.flatMap((reason) => Effect.fail(new HostUnavailable({ reason }))),
                  ),
            ),
          )
          .pipe(
            Effect.mapError((cause) =>
              cause instanceof HostUnavailable
                ? cause
                : new HostUnavailable({ reason: "The host is unreachable." }),
            ),
          );

      const loadFrame: HostApi["loadFrame"] = (source, frame) =>
        get(`${API_PREFIX}/frame`, frameParams({ ...source, ...frame }))
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? response.arrayBuffer.pipe(
                    Effect.mapError(
                      () =>
                        new FrameUnreadable({
                          sourcePath: source.path,
                          reason: "The frame transport returned no bytes.",
                        }),
                    ),
                    Effect.flatMap((body) => decodeFrameEffect(source.path, body)),
                  )
                : errorMessage(response, "The frame service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new FrameUnreadable({ sourcePath: source.path, reason })),
                    ),
                  ),
            ),
          )
          .pipe(
            Effect.mapError((cause) =>
              cause instanceof FrameUnreadable
                ? cause
                : new FrameUnreadable({
                    sourcePath: source.path,
                    reason: "The frame service is unreachable.",
                  }),
            ),
          );

      const listSavedBboxPositions: HostApi["listSavedBboxPositions"] = (workspacePath) =>
        get(`${API_PREFIX}/align/positions`, { workspace: workspacePath }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.Array(Schema.Number))(response).pipe(
                  Effect.mapError(
                    () =>
                      new AlignUnreadable({
                        workspacePath,
                        reason: "The align service returned unreadable positions.",
                      }),
                  ),
                )
              : errorMessage(response, "The align service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AlignUnreadable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AlignUnreadable
              ? cause
              : new AlignUnreadable({ workspacePath, reason: "The align service is unreachable." }),
          ),
        );

      const loadAlignState: HostApi["loadAlignState"] = (workspacePath, pos) =>
        get(`${API_PREFIX}/align/state`, {
          workspace: workspacePath,
          pos: String(pos),
        }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.NullOr(SavedAlignStateSchema))(
                  response,
                ).pipe(
                  Effect.mapError(
                    () =>
                      new AlignUnreadable({
                        workspacePath,
                        reason: "The align service returned an unreadable state.",
                      }),
                  ),
                )
              : errorMessage(response, "The align service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AlignUnreadable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AlignUnreadable
              ? cause
              : new AlignUnreadable({ workspacePath, reason: "The align service is unreachable." }),
          ),
        );

      const detectGrid: HostApi["detectGrid"] = (input: DetectGridInput) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/align/detect`).pipe(
              HttpClientRequest.bodyJsonUnsafe(input),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(DetectGridResultSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new AlignUnreadable({
                          workspacePath: input.source.path,
                          reason: "The align service returned an unreadable detection.",
                        }),
                    ),
                  )
                : errorMessage(response, "The align service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(
                        new AlignUnreadable({ workspacePath: input.source.path, reason }),
                      ),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof AlignUnreadable
                ? cause
                : new AlignUnreadable({
                    workspacePath: input.source.path,
                    reason: "The align service is unreachable.",
                  }),
            ),
          );

      const saveBbox: HostApi["saveBbox"] = (input: SaveBboxInput) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/align/save`).pipe(
              HttpClientRequest.bodyJsonUnsafe(input),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(SaveBboxResultSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new AlignSaveRejected({
                          workspacePath: input.workspacePath,
                          pos: input.pos,
                          reason: "The align service returned an unreadable save result.",
                        }),
                    ),
                  )
                : errorMessage(response, "The align service rejected the save").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(
                        new AlignSaveRejected({
                          workspacePath: input.workspacePath,
                          pos: input.pos,
                          reason,
                        }),
                      ),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof AlignSaveRejected
                ? cause
                : new AlignSaveRejected({
                    workspacePath: input.workspacePath,
                    pos: input.pos,
                    reason: "The align service is unreachable.",
                  }),
            ),
          );

      const inspectCropPosition: HostApi["inspectCropPosition"] = (input: CropPositionInput) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/crop/inspect`).pipe(
              HttpClientRequest.bodyJsonUnsafe(input),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(CropPositionSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new CropUnavailable({
                          workspacePath: input.workspacePath,
                          reason: "The crop service returned unreadable facts.",
                        }),
                    ),
                  )
                : errorMessage(response, "The crop service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(
                        new CropUnavailable({ workspacePath: input.workspacePath, reason }),
                      ),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof CropUnavailable
                ? cause
                : new CropUnavailable({
                    workspacePath: input.workspacePath,
                    reason: "The crop service is unreachable.",
                  }),
            ),
          );

      const startCrop: HostApi["startCrop"] = (input: CropRequest) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/crop/start`).pipe(
              HttpClientRequest.bodyJsonUnsafe(input),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(CropStartResultSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new CropUnavailable({
                          workspacePath: input.workspacePath,
                          reason: "The crop service returned an unreadable start.",
                        }),
                    ),
                  )
                : errorMessage(response, "The crop service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(
                        new CropUnavailable({ workspacePath: input.workspacePath, reason }),
                      ),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof CropUnavailable
                ? cause
                : new CropUnavailable({
                    workspacePath: input.workspacePath,
                    reason: "The crop service is unreachable.",
                  }),
            ),
          );

      const cropProgress: HostApi["cropProgress"] = (requestId) =>
        get(`${API_PREFIX}/crop/progress`, { requestId }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.NullOr(CropProgressSchema))(response).pipe(
                  Effect.mapError(
                    () =>
                      new CropUnavailable({
                        workspacePath: "",
                        reason: "The crop service returned unreadable progress.",
                      }),
                  ),
                )
              : errorMessage(response, "The crop service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new CropUnavailable({ workspacePath: "", reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof CropUnavailable
              ? cause
              : new CropUnavailable({
                  workspacePath: "",
                  reason: "The crop service is unreachable.",
                }),
          ),
        );

      const cropLatest: HostApi["cropLatest"] = (workspacePath) =>
        get(`${API_PREFIX}/crop/latest`, { workspace: workspacePath }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.NullOr(CropProgressSchema))(response).pipe(
                  Effect.mapError(
                    () =>
                      new CropUnavailable({
                        workspacePath,
                        reason: "The crop service returned unreadable progress.",
                      }),
                  ),
                )
              : errorMessage(response, "The crop service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new CropUnavailable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof CropUnavailable
              ? cause
              : new CropUnavailable({ workspacePath, reason: "The crop service is unreachable." }),
          ),
        );

      const cancelCrop: HostApi["cancelCrop"] = (requestId) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/crop/cancel`).pipe(
              HttpClientRequest.bodyJsonUnsafe({ requestId }),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(Schema.NullOr(CropProgressSchema))(
                    response,
                  ).pipe(
                    Effect.mapError(
                      () =>
                        new CropUnavailable({
                          workspacePath: "",
                          reason: "The crop service returned unreadable progress.",
                        }),
                    ),
                  )
                : errorMessage(response, "The crop service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new CropUnavailable({ workspacePath: "", reason })),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof CropUnavailable
                ? cause
                : new CropUnavailable({
                    workspacePath: "",
                    reason: "The crop service is unreachable.",
                  }),
            ),
          );

      const startAnalysis: HostApi["startAnalysis"] = (workspacePath, requestId) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/analysis/start`).pipe(
              HttpClientRequest.bodyJsonUnsafe({ workspacePath, requestId }),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                    Effect.map((value) => value as AnalysisProgress),
                    Effect.mapError(
                      () =>
                        new AnalysisUnavailable({
                          workspacePath,
                          reason: "unreadable analysis start",
                        }),
                    ),
                  )
                : errorMessage(response, "The analysis service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new AnalysisUnavailable({ workspacePath, reason })),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof AnalysisUnavailable
                ? cause
                : new AnalysisUnavailable({
                    workspacePath,
                    reason: "The analysis service is unreachable.",
                  }),
            ),
          );

      const analysisProgress: HostApi["analysisProgress"] = (requestId) =>
        get(`${API_PREFIX}/analysis/progress`, { requestId }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                  Effect.map((value) => value as AnalysisProgress | null),
                  Effect.mapError(
                    () =>
                      new AnalysisUnavailable({
                        workspacePath: "",
                        reason: "unreadable analysis progress",
                      }),
                  ),
                )
              : errorMessage(response, "The analysis service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AnalysisUnavailable({ workspacePath: "", reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AnalysisUnavailable
              ? cause
              : new AnalysisUnavailable({
                  workspacePath: "",
                  reason: "The analysis service is unreachable.",
                }),
          ),
        );

      const readAnalysis = (route: "latest" | "results", workspacePath: string) =>
        get(`${API_PREFIX}/analysis/${route}`, { workspace: workspacePath }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                  Effect.map((value) => value as AnalysisProgress | null),
                  Effect.mapError(
                    () =>
                      new AnalysisUnavailable({
                        workspacePath,
                        reason: "unreadable analysis state",
                      }),
                  ),
                )
              : errorMessage(response, "The analysis service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AnalysisUnavailable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AnalysisUnavailable
              ? cause
              : new AnalysisUnavailable({
                  workspacePath,
                  reason: "The analysis service is unreachable.",
                }),
          ),
        );

      const analysisLatest: HostApi["analysisLatest"] = (path) => readAnalysis("latest", path);
      const analysisResults: HostApi["analysisResults"] = (path) => readAnalysis("results", path);
      const analysisManifest: HostApi["analysisManifest"] = (workspacePath) =>
        get(`${API_PREFIX}/analysis/manifest`, { workspace: workspacePath }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                  Effect.map((value) => value as AnalysisManifest),
                  Effect.mapError(
                    () =>
                      new AnalysisUnavailable({
                        workspacePath,
                        reason: "unreadable analysis manifest",
                      }),
                  ),
                )
              : errorMessage(response, "The analysis service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AnalysisUnavailable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AnalysisUnavailable
              ? cause
              : new AnalysisUnavailable({
                  workspacePath,
                  reason: "The analysis service is unreachable.",
                }),
          ),
        );

      const readExcludedRois: HostApi["readExcludedRois"] = (workspacePath) =>
        get(`${API_PREFIX}/analysis/excluded-rois`, { workspace: workspacePath }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(ExcludedRoisDocumentSchema)(response).pipe(
                  Effect.mapError(
                    () =>
                      new AnalysisUnavailable({
                        workspacePath,
                        reason: "unreadable excluded ROIs",
                      }),
                  ),
                )
              : errorMessage(response, "The analysis service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AnalysisUnavailable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AnalysisUnavailable
              ? cause
              : new AnalysisUnavailable({
                  workspacePath,
                  reason: "The analysis service is unreachable.",
                }),
          ),
        );

      const saveExcludedRois: HostApi["saveExcludedRois"] = (workspacePath, document, expected) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/analysis/excluded-rois`).pipe(
              HttpClientRequest.bodyJsonUnsafe({ workspacePath, document, expected }),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(ExcludedRoisDocumentSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new AnalysisUnavailable({
                          workspacePath,
                          reason: "unreadable excluded ROIs save result",
                        }),
                    ),
                  )
                : errorMessage(response, "The analysis service rejected the save").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new AnalysisUnavailable({ workspacePath, reason })),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof AnalysisUnavailable
                ? cause
                : new AnalysisUnavailable({
                    workspacePath,
                    reason: "The analysis service is unreachable.",
                  }),
            ),
          );

      const taskRead = (path: string, urlParams?: Record<string, string>) =>
        get(path, urlParams).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                  Effect.mapError(
                    () => new TaskUnavailable({ reason: "unreadable task response" }),
                  ),
                )
              : errorMessage(response, "The task service failed").pipe(
                  Effect.flatMap((reason) => Effect.fail(new TaskUnavailable({ reason }))),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof TaskUnavailable
              ? cause
              : new TaskUnavailable({ reason: "The task service is unreachable." }),
          ),
        );

      const listTasks: HostApi["listTasks"] = () =>
        taskRead(`${API_PREFIX}/tasks`).pipe(Effect.map((value) => value as TaskSummary[]));
      const task: HostApi["task"] = (taskId) =>
        taskRead(`${API_PREFIX}/tasks/task`, { taskId }).pipe(
          Effect.map((value) => value as TaskDetail),
        );
      const step: HostApi["step"] = (stepId) =>
        taskRead(`${API_PREFIX}/tasks/step`, { stepId }).pipe(
          Effect.map((value) => value as StepDetail),
        );
      const taskCommand = (path: string, body: unknown) =>
        http
          .execute(HttpClientRequest.post(path).pipe(HttpClientRequest.bodyJsonUnsafe(body)))
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                    Effect.map((value) => value as TaskDetail),
                    Effect.mapError(
                      () => new TaskUnavailable({ reason: "unreadable task response" }),
                    ),
                  )
                : errorMessage(response, "The task service failed").pipe(
                    Effect.flatMap((reason) => Effect.fail(new TaskUnavailable({ reason }))),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof TaskUnavailable
                ? cause
                : new TaskUnavailable({ reason: "The task service is unreachable." }),
            ),
          );
      const cancelTask: HostApi["cancelTask"] = (taskId) =>
        taskCommand(`${API_PREFIX}/tasks/cancel`, { taskId });
      const dismissTask: HostApi["dismissTask"] = (taskId) =>
        taskCommand(`${API_PREFIX}/tasks/dismiss`, { taskId });
      const cancelStep: HostApi["cancelStep"] = (stepId) =>
        taskCommand(`${API_PREFIX}/tasks/step/cancel`, { stepId });
      const retryStep: HostApi["retryStep"] = (stepId) =>
        taskCommand(`${API_PREFIX}/tasks/step/retry`, { stepId });

      const scanRoiWorkspace: HostApi["scanRoiWorkspace"] = (workspacePath) =>
        get(`${API_PREFIX}/annotate/scan`, { workspace: workspacePath }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                  Effect.map((value) => value as RoiWorkspaceScan),
                  Effect.mapError(
                    () => new AnnotateUnavailable({ workspacePath, reason: "unreadable ROI scan" }),
                  ),
                )
              : errorMessage(response, "The annotate service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AnnotateUnavailable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AnnotateUnavailable
              ? cause
              : new AnnotateUnavailable({
                  workspacePath,
                  reason: "The annotate service is unreachable.",
                }),
          ),
        );

      const listAnnotationLabels: HostApi["listAnnotationLabels"] = (workspacePath) =>
        get(`${API_PREFIX}/annotate/labels`, { workspace: workspacePath }).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                  Effect.map((value) => value as AnnotationLabel[]),
                  Effect.mapError(
                    () => new AnnotateUnavailable({ workspacePath, reason: "unreadable labels" }),
                  ),
                )
              : errorMessage(response, "The annotate service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AnnotateUnavailable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AnnotateUnavailable
              ? cause
              : new AnnotateUnavailable({
                  workspacePath,
                  reason: "The annotate service is unreachable.",
                }),
          ),
        );

      const saveAnnotationLabels: HostApi["saveAnnotationLabels"] = (workspacePath, labels) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/annotate/labels`).pipe(
              HttpClientRequest.bodyJsonUnsafe({ workspacePath, labels }),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                    Effect.map((value) => value as AnnotationLabel[]),
                    Effect.mapError(
                      () => new AnnotateUnavailable({ workspacePath, reason: "unreadable labels" }),
                    ),
                  )
                : errorMessage(response, "The annotate service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new AnnotateUnavailable({ workspacePath, reason })),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof AnnotateUnavailable
                ? cause
                : new AnnotateUnavailable({
                    workspacePath,
                    reason: "The annotate service is unreachable.",
                  }),
            ),
          );

      const roiFrameParams = (workspacePath: string, frame: RoiFrameIndex) => ({
        workspace: workspacePath,
        pos: String(frame.pos),
        roi: String(frame.roi),
        channel: String(frame.channel),
        time: String(frame.time),
        z: String(frame.z),
      });

      const loadRoiFrame: HostApi["loadRoiFrame"] = (workspacePath, frame) =>
        get(`${API_PREFIX}/annotate/frame`, roiFrameParams(workspacePath, frame)).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? response.arrayBuffer.pipe(
                  Effect.mapError(
                    () =>
                      new FrameUnreadable({
                        sourcePath: workspacePath,
                        reason: "no ROI frame bytes",
                      }),
                  ),
                  Effect.flatMap((body) => decodeFrameEffect(workspacePath, body)),
                )
              : errorMessage(response, "The annotate service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new FrameUnreadable({ sourcePath: workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof FrameUnreadable
              ? cause
              : new FrameUnreadable({
                  sourcePath: workspacePath,
                  reason: "The annotate service is unreachable.",
                }),
          ),
        );

      const loadRoiAnnotation: HostApi["loadRoiAnnotation"] = (workspacePath, frame) =>
        get(`${API_PREFIX}/annotate/annotation`, roiFrameParams(workspacePath, frame)).pipe(
          Effect.flatMap((response) =>
            response.status === 200
              ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                  Effect.map((value) => {
                    const raw = value as {
                      annotation: RoiFrameAnnotation;
                      mask?: { width: number; height: number; base64: string } | null;
                    };
                    return {
                      annotation: raw.annotation ?? {},
                      ...(raw.mask == null
                        ? {}
                        : {
                            mask: {
                              width: raw.mask.width,
                              height: raw.mask.height,
                              format: (raw.mask as { format?: string }).format ?? "png",
                              bytes: base64ToBytes(raw.mask.base64),
                            },
                          }),
                    } satisfies LoadedRoiAnnotation;
                  }),
                  Effect.mapError(
                    () =>
                      new AnnotateUnavailable({ workspacePath, reason: "unreadable annotation" }),
                  ),
                )
              : errorMessage(response, "The annotate service failed").pipe(
                  Effect.flatMap((reason) =>
                    Effect.fail(new AnnotateUnavailable({ workspacePath, reason })),
                  ),
                ),
          ),
          Effect.mapError((cause) =>
            cause instanceof AnnotateUnavailable
              ? cause
              : new AnnotateUnavailable({
                  workspacePath,
                  reason: "The annotate service is unreachable.",
                }),
          ),
        );

      const saveRoiAnnotation: HostApi["saveRoiAnnotation"] = (workspacePath, frame, annotation) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/annotate/annotation`).pipe(
              HttpClientRequest.bodyJsonUnsafe({
                workspacePath,
                frame,
                ...(annotation.classificationLabelId === undefined
                  ? {}
                  : { classificationLabelId: annotation.classificationLabelId }),
                ...(annotation.mask === undefined
                  ? {}
                  : {
                      mask: {
                        width: annotation.mask.width,
                        height: annotation.mask.height,
                        format: annotation.mask.format ?? "raw",
                        base64: bytesToBase64(annotation.mask.bytes),
                      },
                    }),
              }),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                    Effect.map((value) => value as RoiFrameAnnotation),
                    Effect.mapError(
                      () =>
                        new AnnotateUnavailable({
                          workspacePath,
                          reason: "unreadable annotation result",
                        }),
                    ),
                  )
                : errorMessage(response, "The annotate service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new AnnotateUnavailable({ workspacePath, reason })),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof AnnotateUnavailable
                ? cause
                : new AnnotateUnavailable({
                    workspacePath,
                    reason: "The annotate service is unreachable.",
                  }),
            ),
          );

      const smartSegment: HostApi["smartSegment"] = (workspacePath, frame, points, contrast) =>
        http
          .execute(
            HttpClientRequest.post(`${API_PREFIX}/annotate/smart-segment`).pipe(
              HttpClientRequest.bodyJsonUnsafe({
                workspacePath,
                frame,
                points,
                ...(contrast === undefined ? {} : { contrast }),
              }),
            ),
          )
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(Schema.Unknown)(response).pipe(
                    Effect.map((value) => {
                      const raw = value as {
                        version: number;
                        width: number;
                        height: number;
                        base64: string;
                      };
                      return {
                        version: raw.version,
                        width: raw.width,
                        height: raw.height,
                        mask: base64ToBytes(raw.base64),
                      } satisfies SmartSegmentResult;
                    }),
                    Effect.mapError(
                      () =>
                        new AnnotateUnavailable({
                          workspacePath,
                          reason: "unreadable Smart segment result",
                        }),
                    ),
                  )
                : errorMessage(response, "The Smart segment service failed").pipe(
                    Effect.flatMap((reason) =>
                      Effect.fail(new AnnotateUnavailable({ workspacePath, reason })),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof AnnotateUnavailable
                ? cause
                : new AnnotateUnavailable({
                    workspacePath,
                    reason: "The Smart segment service is unreachable.",
                  }),
            ),
          );

      // Re-exported so a test or host can encode a fixture with the same container.
      void encodeFrame;
      return FullstackApi.of({
        readInferenceStatus,
        readWorkspace,
        readAssayDocument,
        saveAssayDocument,
        inspectSource,
        listDirectory,
        createDirectory,
        loadFrame,
        listSavedBboxPositions,
        loadAlignState,
        detectGrid,
        saveBbox,
        inspectCropPosition,
        startCrop,
        cropProgress,
        cropLatest,
        cancelCrop,
        startAnalysis,
        analysisProgress,
        analysisLatest,
        analysisResults,
        analysisManifest,
        readTraceTable: (workspacePath, run, path) =>
          readTraceTable(http, `${API_PREFIX}/files`, workspacePath, run, path).pipe(
            Effect.mapError((reason) => new AnalysisUnavailable({ workspacePath, reason })),
          ),
        readExcludedRois,
        saveExcludedRois,
        listTasks,
        task,
        step,
        cancelTask,
        dismissTask,
        cancelStep,
        retryStep,
        scanRoiWorkspace,
        listAnnotationLabels,
        saveAnnotationLabels,
        loadRoiFrame,
        loadRoiAnnotation,
        saveRoiAnnotation,
        smartSegment,
      });
    }),
  );

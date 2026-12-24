import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { layerHttp } from "@effect/ui/html/HtmlServerHttp";
import { Context, Effect, Layer, Schema } from "effect";
import { HttpRouter, HttpServerRequest, HttpServerResponse } from "effect/http";

import { resolveWorkspaceFile, makeFsRootPolicy, type FsRootPolicy } from "./fs-policy";
import {
  API_PREFIX,
  base64ToBytes,
  bytesToBase64,
  CLIENT_SCRIPT_PATH,
  encodeFrame,
  FrameIndexValueSchema,
  FullstackApi,
  FullstackApp,
  FullstackRoute,
  TRACE_PREVIEW_BYTES,
  type FrameIndex,
  type SourceDescriptor,
} from "./shared";
import { CLIENT_STYLESHEET_PATH, FAVICON_PATH, renderDocument } from "./document";
import { loadNativeWebMcpTools } from "./native-api";
import { encodeMaskPng } from "./png";
import { hostedWebMcpTools, WEBMCP_CATALOG_PATH } from "./webmcp";

const renderBudget = "3 seconds";

/** Reject floats, strings, NaN, and non-positive values from a JSON body. */
const positiveInteger = (value: unknown): number | null =>
  typeof value === "number" && Number.isSafeInteger(value) && value > 0 ? value : null;

type ApiShape = Context.Service.Shape<typeof FullstackApi>;

const json = (body: unknown, status = 200) => HttpServerResponse.jsonUnsafe(body, { status });

const failure = (status: number, tag: string, message: string) =>
  json({ _tag: tag, message }, status);

const searchOf = (request: HttpServerRequest.HttpServerRequest): URLSearchParams =>
  new URL(request.url, "http://localhost").searchParams;

const workspaceParams = (
  request: HttpServerRequest.HttpServerRequest,
):
  | { readonly workspacePath: string }
  | { readonly error: HttpServerResponse.HttpServerResponse } => {
  const workspacePath = searchOf(request).get("workspace");
  return workspacePath === null || workspacePath.trim() === ""
    ? { error: failure(400, "WorkspaceUnreadable", "A workspace path is required.") }
    : { workspacePath };
};

const workspaceApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    router.add(
      "GET",
      `${API_PREFIX}/workspace`,
      Effect.gen(function* () {
        const request = yield* HttpServerRequest.HttpServerRequest;
        const params = workspaceParams(request);
        if ("error" in params) return params.error;
        return yield* api.readWorkspace(params.workspacePath).pipe(
          Effect.map((overview) => json(overview)),
          Effect.catchTags({
            WorkspaceUnreadable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
            NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
          }),
        );
      }),
    ),
  );

const AssaySaveBody = Schema.Struct({
  workspacePath: Schema.String,
  json: Schema.String,
});

const assayApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    Effect.gen(function* () {
      yield* router.add(
        "GET",
        `${API_PREFIX}/assay`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* api.readAssayDocument(params.workspacePath).pipe(
            Effect.map((document) => json(document)),
            Effect.catchTags({
              AssayUnreadable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/assay`,
        Effect.gen(function* () {
          const body = yield* HttpServerRequest.schemaBodyJson(AssaySaveBody);
          return yield* api.saveAssayDocument(body.workspacePath, body.json).pipe(
            Effect.map((result) => json(result)),
            Effect.catchTags({
              AssaySaveRejected: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
    }),
  );

const sourceApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    router.add(
      "GET",
      `${API_PREFIX}/source`,
      Effect.gen(function* () {
        const request = yield* HttpServerRequest.HttpServerRequest;
        const params = searchOf(request);
        const kind = params.get("kind");
        const path = params.get("path");
        if (kind === null || path === null) {
          return failure(400, "SourceUnreadable", "A source kind and path are required.");
        }
        const subfolderTemplate = params.get("subfolderTemplate");
        const filenameTemplate = params.get("filenameTemplate");
        const source: SourceDescriptor = {
          kind,
          path,
          ...(subfolderTemplate === null ? {} : { subfolderTemplate }),
          ...(filenameTemplate === null ? {} : { filenameTemplate }),
        };
        return yield* api.inspectSource(source).pipe(
          Effect.map((inspection) => json(inspection)),
          Effect.catchTags({
            SourceUnreadable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
            NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
          }),
        );
      }),
    ),
  );

const HostCreateBody = Schema.Struct({
  parentPath: Schema.String,
  name: Schema.String,
});

const hostApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    Effect.gen(function* () {
      yield* router.add(
        "GET",
        `${API_PREFIX}/host/list`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const path = searchOf(request).get("path");
          return yield* api.listDirectory(path).pipe(
            Effect.map((directory) => json(directory)),
            Effect.catchTags({
              HostUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/host/create`,
        Effect.gen(function* () {
          const body = yield* HttpServerRequest.schemaBodyJson(HostCreateBody);
          return yield* api.createDirectory(body.parentPath, body.name).pipe(
            Effect.map((result) => json(result)),
            Effect.catchTags({
              HostUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
            }),
          );
        }),
      );
    }),
  );

const parseIndex = (params: URLSearchParams, name: string): number | string => {
  const raw = params.get(name);
  if (raw === null) return 0;
  const value = raw.trim() === "" ? Number.NaN : Number(raw);
  return Schema.is(FrameIndexValueSchema)(value)
    ? value
    : `${name} must be an integer from 0 to 4294967295.`;
};

type FrameRequest =
  | { readonly source: SourceDescriptor; readonly frame: FrameIndex }
  | { readonly error: string };

const readFrameRequest = (params: URLSearchParams): FrameRequest | undefined => {
  const kind = params.get("kind");
  const path = params.get("path");
  if (kind === null || path === null) return undefined;
  const subfolderTemplate = params.get("subfolderTemplate");
  const filenameTemplate = params.get("filenameTemplate");
  const pos = parseIndex(params, "pos");
  if (typeof pos === "string") return { error: pos };
  const channel = parseIndex(params, "channel");
  if (typeof channel === "string") return { error: channel };
  const time = parseIndex(params, "time");
  if (typeof time === "string") return { error: time };
  const z = parseIndex(params, "z");
  if (typeof z === "string") return { error: z };
  return {
    source: {
      kind,
      path,
      ...(subfolderTemplate === null ? {} : { subfolderTemplate }),
      ...(filenameTemplate === null ? {} : { filenameTemplate }),
    },
    frame: { pos, channel, time, z },
  };
};

const alignApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    Effect.gen(function* () {
      yield* router.add(
        "GET",
        `${API_PREFIX}/align/positions`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* api.listSavedBboxPositions(params.workspacePath).pipe(
            Effect.map((positions) => json(positions)),
            Effect.catchTags({
              AlignUnreadable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/align/state`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = searchOf(request);
          const workspacePath = params.get("workspace");
          const pos = parseIndex(params, "pos");
          if (workspacePath === null || workspacePath.trim() === "") {
            return failure(400, "AlignUnreadable", "A workspace path is required.");
          }
          if (typeof pos === "string") return failure(422, "AlignUnreadable", pos);
          return yield* api.loadAlignState(workspacePath, pos).pipe(
            Effect.map((state) => json(state)),
            Effect.catchTags({
              AlignUnreadable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/align/detect`,
        Effect.gen(function* () {
          const input = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as Parameters<
            ApiShape["detectGrid"]
          >[0];
          return yield* api.detectGrid(input).pipe(
            Effect.map((result) => json(result)),
            Effect.catchTags({
              AlignUnreadable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/align/save`,
        Effect.gen(function* () {
          const input = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as Parameters<
            ApiShape["saveBbox"]
          >[0];
          return yield* api.saveBbox(input).pipe(
            Effect.map((result) => json(result)),
            Effect.catchTags({
              AlignSaveRejected: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
    }),
  );

const cropApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    Effect.gen(function* () {
      yield* router.add(
        "POST",
        `${API_PREFIX}/crop/inspect`,
        Effect.gen(function* () {
          const input = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as Parameters<
            ApiShape["inspectCropPosition"]
          >[0];
          return yield* api.inspectCropPosition(input).pipe(
            Effect.map((result) => json(result)),
            Effect.catchTags({
              CropUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/crop/start`,
        Effect.gen(function* () {
          const input = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as Parameters<
            ApiShape["startCrop"]
          >[0];
          return yield* api.startCrop(input).pipe(
            Effect.map((result) => json(result)),
            Effect.catchTags({
              CropUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/crop/progress`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const requestId = searchOf(request).get("requestId");
          if (requestId === null || requestId.trim() === "") {
            return failure(400, "CropUnavailable", "A crop request id is required.");
          }
          return yield* api.cropProgress(requestId).pipe(
            Effect.map((progress) => json(progress)),
            Effect.catchTags({
              CropUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/crop/latest`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* api.cropLatest(params.workspacePath).pipe(
            Effect.map((progress) => json(progress)),
            Effect.catchTags({
              CropUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/crop/cancel`,
        Effect.gen(function* () {
          const body = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as {
            readonly requestId?: unknown;
          };
          if (typeof body.requestId !== "string" || body.requestId.trim() === "") {
            return failure(400, "CropUnavailable", "A crop request id is required.");
          }
          return yield* api.cancelCrop(body.requestId).pipe(
            Effect.map((progress) => json(progress)),
            Effect.catchTags({
              CropUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
    }),
  );

const analysisApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    Effect.gen(function* () {
      yield* router.add(
        "POST",
        `${API_PREFIX}/analysis/start`,
        Effect.gen(function* () {
          const body = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as {
            readonly workspacePath?: unknown;
            readonly requestId?: unknown;
          };
          if (typeof body.workspacePath !== "string" || typeof body.requestId !== "string") {
            return failure(400, "AnalysisUnavailable", "workspacePath and requestId are required.");
          }
          return yield* api.startAnalysis(body.workspacePath, body.requestId).pipe(
            Effect.map((progress) => json(progress)),
            Effect.catchTags({
              AnalysisUnavailable: (error) =>
                Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      const readProgress = (requestId: string) =>
        api.analysisProgress(requestId).pipe(
          Effect.map((progress) => json(progress)),
          Effect.catchTags({
            AnalysisUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
            NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
          }),
        );
      yield* router.add(
        "GET",
        `${API_PREFIX}/analysis/progress`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const requestId = searchOf(request).get("requestId");
          if (requestId === null)
            return failure(400, "AnalysisUnavailable", "requestId is required.");
          return yield* readProgress(requestId);
        }),
      );
      const readWorkspaceProgress = (workspacePath: string) =>
        api.analysisLatest(workspacePath).pipe(
          Effect.map((progress) => json(progress)),
          Effect.catchTags({
            AnalysisUnavailable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
            NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
          }),
        );
      yield* router.add(
        "GET",
        `${API_PREFIX}/analysis/latest`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* readWorkspaceProgress(params.workspacePath);
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/analysis/results`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* api.analysisResults(params.workspacePath).pipe(
            Effect.map((progress) => json(progress)),
            Effect.catchTags({
              AnalysisUnavailable: (error) =>
                Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/analysis/excluded-rois`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* api.readExcludedRois(params.workspacePath).pipe(
            Effect.map((document) => json(document)),
            Effect.catchTags({
              AnalysisUnavailable: (error) =>
                Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/analysis/excluded-rois`,
        Effect.gen(function* () {
          const body = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as {
            readonly workspacePath?: unknown;
            readonly document?: unknown;
            readonly expected?: unknown;
          };
          if (
            typeof body.workspacePath !== "string" ||
            typeof body.document !== "object" ||
            body.document === null
          ) {
            return failure(400, "AnalysisUnavailable", "workspacePath and document are required.");
          }
          return yield* api
            .saveExcludedRois(
              body.workspacePath,
              body.document as Parameters<ApiShape["saveExcludedRois"]>[1],
              body.expected as Parameters<ApiShape["saveExcludedRois"]>[2],
            )
            .pipe(
              Effect.map((document) => json(document)),
              Effect.catchTags({
                AnalysisUnavailable: (error) =>
                  Effect.succeed(failure(422, error._tag, error.reason)),
                NativeUnavailable: (error) =>
                  Effect.succeed(failure(503, error._tag, error.reason)),
              }),
            );
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/analysis/manifest`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* api.analysisManifest(params.workspacePath).pipe(
            Effect.map((manifest) => json(manifest)),
            Effect.catchTags({
              AnalysisUnavailable: (error) =>
                Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
    }),
  );

const tasksApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    Effect.gen(function* () {
      const taskRead = (
        effect: Effect.Effect<unknown, { readonly _tag: string; readonly reason: string }>,
      ) =>
        effect.pipe(
          Effect.map((value) => json(value)),
          Effect.catch((error) =>
            Effect.succeed(
              failure(error._tag === "NativeUnavailable" ? 503 : 422, error._tag, error.reason),
            ),
          ),
        );
      const readTaskBody = (body: unknown, key: "taskId" | "stepId"): string | null => {
        if (typeof body !== "object" || body === null) return null;
        const value = (body as Record<string, unknown>)[key];
        return typeof value === "string" ? value : null;
      };

      yield* router.add("GET", `${API_PREFIX}/tasks`, taskRead(api.listTasks()));
      yield* router.add(
        "GET",
        `${API_PREFIX}/tasks/task`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const taskId = searchOf(request).get("taskId");
          if (taskId === null) return failure(400, "TaskUnavailable", "taskId is required.");
          return yield* taskRead(api.task(taskId));
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/tasks/step`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const stepId = searchOf(request).get("stepId");
          if (stepId === null) return failure(400, "TaskUnavailable", "stepId is required.");
          return yield* taskRead(api.step(stepId));
        }),
      );
      for (const [path, key, run] of [
        [`${API_PREFIX}/tasks/cancel`, "taskId", api.cancelTask] as const,
        [`${API_PREFIX}/tasks/dismiss`, "taskId", api.dismissTask] as const,
        [`${API_PREFIX}/tasks/step/cancel`, "stepId", api.cancelStep] as const,
        [`${API_PREFIX}/tasks/step/retry`, "stepId", api.retryStep] as const,
      ]) {
        yield* router.add(
          "POST",
          path,
          Effect.gen(function* () {
            const body = yield* HttpServerRequest.schemaBodyJson(Schema.Unknown);
            const id = readTaskBody(body, key);
            if (id === null) return failure(400, "TaskUnavailable", `${key} is required.`);
            return yield* taskRead(run(id));
          }),
        );
      }
    }),
  );

const annotateApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    Effect.gen(function* () {
      yield* router.add(
        "GET",
        `${API_PREFIX}/annotate/scan`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* api.scanRoiWorkspace(params.workspacePath).pipe(
            Effect.map((scan) => json(scan)),
            Effect.catchTags({
              AnnotateUnavailable: (error) =>
                Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/annotate/labels`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const params = workspaceParams(request);
          if ("error" in params) return params.error;
          return yield* api.listAnnotationLabels(params.workspacePath).pipe(
            Effect.map((labels) => json(labels)),
            Effect.catchTags({
              AnnotateUnavailable: (error) =>
                Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/annotate/labels`,
        Effect.gen(function* () {
          const body = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as {
            readonly workspacePath?: unknown;
            readonly labels?: unknown;
          };
          if (typeof body.workspacePath !== "string" || !Array.isArray(body.labels)) {
            return failure(400, "AnnotateUnavailable", "workspacePath and labels are required.");
          }
          return yield* api.saveAnnotationLabels(body.workspacePath, body.labels).pipe(
            Effect.map((labels) => json(labels)),
            Effect.catchTags({
              AnnotateUnavailable: (error) =>
                Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      const roiParams = (request: HttpServerRequest.HttpServerRequest) => {
        const params = searchOf(request);
        const workspace = params.get("workspace");
        const num = (name: string) => parseIndex(params, name);
        const pos = num("pos");
        const roi = num("roi");
        const channel = num("channel");
        const time = num("time");
        const z = num("z");
        if (
          workspace === null ||
          [pos, roi, channel, time, z].some((value) => typeof value === "string")
        ) {
          return null;
        }
        return {
          workspace,
          frame: {
            pos: pos as number,
            roi: roi as number,
            channel: channel as number,
            time: time as number,
            z: z as number,
          },
        };
      };
      yield* router.add(
        "GET",
        `${API_PREFIX}/annotate/frame`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const parsed = roiParams(request);
          if (parsed === null)
            return failure(400, "AnnotateUnavailable", "workspace and frame indices are required.");
          return yield* api.loadRoiFrame(parsed.workspace, parsed.frame).pipe(
            Effect.map((frame) =>
              HttpServerResponse.uint8Array(encodeFrame(frame), {
                contentType: "application/octet-stream",
              }),
            ),
            Effect.catchTags({
              FrameUnreadable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "GET",
        `${API_PREFIX}/annotate/annotation`,
        Effect.gen(function* () {
          const request = yield* HttpServerRequest.HttpServerRequest;
          const parsed = roiParams(request);
          if (parsed === null)
            return failure(400, "AnnotateUnavailable", "workspace and frame indices are required.");
          return yield* api.loadRoiAnnotation(parsed.workspace, parsed.frame).pipe(
            Effect.map((loaded) =>
              json({
                annotation: loaded.annotation,
                ...(loaded.mask === undefined
                  ? {}
                  : {
                      mask: {
                        width: loaded.mask.width,
                        height: loaded.mask.height,
                        format: loaded.mask.format,
                        base64: bytesToBase64(loaded.mask.bytes),
                      },
                    }),
              }),
            ),
            Effect.catchTags({
              AnnotateUnavailable: (error) =>
                Effect.succeed(failure(422, error._tag, error.reason)),
              NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
            }),
          );
        }),
      );
      yield* router.add(
        "POST",
        `${API_PREFIX}/annotate/annotation`,
        Effect.gen(function* () {
          const body = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as {
            readonly workspacePath?: unknown;
            readonly frame?: unknown;
            readonly classificationLabelId?: unknown;
            readonly mask?: {
              readonly width?: unknown;
              readonly height?: unknown;
              readonly base64?: unknown;
            } | null;
          };
          if (
            typeof body.workspacePath !== "string" ||
            typeof body.frame !== "object" ||
            body.frame === null
          ) {
            return failure(400, "AnnotateUnavailable", "workspacePath and frame are required.");
          }
          let mask:
            | { width: number; height: number; format: string; bytes: Uint8Array }
            | undefined;
          if (body.mask != null) {
            const width = positiveInteger(body.mask.width);
            const height = positiveInteger(body.mask.height);
            if (width === null || height === null) {
              return failure(
                400,
                "AnnotateUnavailable",
                "mask width and height must be positive integers.",
              );
            }
            const encoded = typeof body.mask.base64 === "string" ? body.mask.base64 : null;
            if (encoded === null) {
              return failure(400, "AnnotateUnavailable", "mask base64 is required.");
            }
            let raw: Uint8Array;
            try {
              raw = base64ToBytes(encoded);
            } catch {
              return failure(400, "AnnotateUnavailable", "mask base64 is invalid.");
            }
            const pixels = width * height;
            if (!Number.isSafeInteger(pixels)) {
              return failure(400, "AnnotateUnavailable", "mask dimensions are too large.");
            }
            const format = String((body.mask as { format?: unknown }).format ?? "png");
            if (format === "raw") {
              if (raw.length !== pixels) {
                return failure(
                  400,
                  "AnnotateUnavailable",
                  "raw mask length does not match width × height.",
                );
              }
              mask = { width, height, format: "png", bytes: encodeMaskPng(raw, width, height) };
            } else {
              mask = { width, height, format, bytes: raw };
            }
          }
          const annotation = {
            ...(typeof body.classificationLabelId === "string"
              ? { classificationLabelId: body.classificationLabelId }
              : {}),
            ...(mask === undefined ? {} : { mask }),
          };
          return yield* api
            .saveRoiAnnotation(body.workspacePath, body.frame as never, annotation)
            .pipe(
              Effect.map((saved) => json(saved)),
              Effect.catchTags({
                AnnotateUnavailable: (error) =>
                  Effect.succeed(failure(422, error._tag, error.reason)),
                NativeUnavailable: (error) =>
                  Effect.succeed(failure(503, error._tag, error.reason)),
              }),
            );
        }),
      );

      yield* router.add(
        "POST",
        `${API_PREFIX}/annotate/smart-segment`,
        Effect.gen(function* () {
          const body = (yield* HttpServerRequest.schemaBodyJson(Schema.Unknown)) as {
            readonly workspacePath?: unknown;
            readonly frame?: unknown;
            readonly points?: unknown;
            readonly contrast?: unknown;
          };
          if (
            typeof body.workspacePath !== "string" ||
            typeof body.frame !== "object" ||
            body.frame === null ||
            !Array.isArray(body.points)
          ) {
            return failure(
              400,
              "AnnotateUnavailable",
              "workspacePath, frame and points are required.",
            );
          }
          const contrast =
            typeof body.contrast === "object" && body.contrast !== null
              ? (body.contrast as { readonly min: number; readonly max: number })
              : undefined;
          return yield* api
            .smartSegment(body.workspacePath, body.frame as never, body.points as never, contrast)
            .pipe(
              Effect.map((result) =>
                json({
                  version: result.version,
                  width: result.width,
                  height: result.height,
                  base64: bytesToBase64(result.mask),
                }),
              ),
              Effect.catchTags({
                AnnotateUnavailable: (error) =>
                  Effect.succeed(failure(422, error._tag, error.reason)),
                NativeUnavailable: (error) =>
                  Effect.succeed(failure(503, error._tag, error.reason)),
              }),
            );
        }),
      );
    }),
  );

const filesApi = (policy: FsRootPolicy, api: ApiShape) =>
  HttpRouter.use((router) =>
    router.add(
      "GET",
      `${API_PREFIX}/files`,
      Effect.gen(function* () {
        const request = yield* HttpServerRequest.HttpServerRequest;
        const params = searchOf(request);
        const workspacePath = params.get("workspace");
        const relativePath = params.get("path");
        if (workspacePath === null || relativePath === null) {
          return failure(400, "FileUnreadable", "workspace and path are required.");
        }
        // A request never chooses its own root. `workspace` must already be in
        // the server policy, and the downloaded object must realpath inside it.
        const resolution = yield* Effect.promise(() =>
          resolveWorkspaceFile(policy, workspacePath, relativePath),
        );
        if (resolution.kind === "denied") {
          return failure(
            403,
            "FileUnreadable",
            "The requested file is outside the allowed workspace.",
          );
        }
        if (resolution.kind === "notFound") {
          return failure(404, "FileUnreadable", "The requested file does not exist.");
        }
        const file = Bun.file(resolution.canonicalPath);
        const exists = yield* Effect.promise(() => file.exists());
        if (!exists) return failure(404, "FileUnreadable", "The requested file does not exist.");
        const inspect = params.get("inspect") === "trace";
        const run = params.get("run");
        if (inspect && (!run || relativePath !== resolution.canonicalPath))
          return failure(409, "FileUnreadable", "The published trace path or run has changed.");
        // Bound both the advertised size and the actual read in case the file
        // changes after stat. Keep ordinary downloads and PDF export unlimited.
        if (inspect && file.size > TRACE_PREVIEW_BYTES)
          return failure(413, "FileUnreadable", "Table exceeds the 4 MiB inspector limit.");
        const blob = inspect ? file.slice(0, TRACE_PREVIEW_BYTES + 1) : file;
        const bytes = new Uint8Array(yield* Effect.promise(() => blob.arrayBuffer()));
        if (inspect && bytes.length > TRACE_PREVIEW_BYTES)
          return failure(413, "FileUnreadable", "Table exceeds the 4 MiB inspector limit.");
        // A plot path can be reused by a different run while a tab or PDF
        // exporter still holds the old URL. Check after reading the bytes.
        if (run !== null) {
          const current = yield* api.analysisLatest(workspacePath).pipe(
            Effect.map(
              (latest) =>
                latest?.status === "completed" &&
                latest.requestId === run &&
                latest.resultFiles.some((result) => result.path === resolution.canonicalPath),
            ),
            Effect.catch(() => Effect.succeed(false)),
          );
          if (!current)
            return failure(
              409,
              "FileUnreadable",
              "Analysis changed. Refresh the results before exporting.",
            );
        }
        return HttpServerResponse.uint8Array(bytes, {
          contentType: file.type || "application/octet-stream",
          headers: { "cache-control": "no-store" },
        });
      }),
    ),
  );

const frameApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    router.add(
      "GET",
      `${API_PREFIX}/frame`,
      Effect.gen(function* () {
        const request = yield* HttpServerRequest.HttpServerRequest;
        const frameRequest = readFrameRequest(searchOf(request));
        if (frameRequest === undefined) {
          return failure(400, "FrameUnreadable", "A source kind and path are required.");
        }
        if ("error" in frameRequest) {
          return failure(422, "FrameUnreadable", frameRequest.error);
        }
        return yield* api.loadFrame(frameRequest.source, frameRequest.frame).pipe(
          Effect.map((frame) =>
            HttpServerResponse.uint8Array(encodeFrame(frame), {
              contentType: "application/octet-stream",
            }),
          ),
          Effect.catchTags({
            FrameUnreadable: (error) => Effect.succeed(failure(422, error._tag, error.reason)),
            NativeUnavailable: (error) => Effect.succeed(failure(503, error._tag, error.reason)),
          }),
        );
      }),
    ),
  );

const clientApi = (options?: FullstackHandlerOptions) =>
  HttpRouter.use((router) =>
    Effect.gen(function* () {
      yield* router.add(
        "GET",
        CLIENT_SCRIPT_PATH,
        Effect.succeed(
          HttpServerResponse.text(
            options?.clientScript ??
              "/* LiSCA fullstack client bundle was not built for this handler. */\n",
            {
              contentType: "text/javascript; charset=utf-8",
              headers: { "cache-control": "no-store" },
            },
          ),
        ),
      );
      if (options?.clientStylesheet !== undefined) {
        yield* router.add(
          "GET",
          CLIENT_STYLESHEET_PATH,
          Effect.succeed(
            HttpServerResponse.text(options.clientStylesheet, {
              contentType: "text/css; charset=utf-8",
              headers: { "cache-control": "no-store" },
            }),
          ),
        );
      }
      if (options?.clientIcon !== undefined) {
        yield* router.add(
          "GET",
          FAVICON_PATH,
          Effect.succeed(
            HttpServerResponse.uint8Array(options.clientIcon, {
              contentType: "image/x-icon",
              headers: { "cache-control": "no-store" },
            }),
          ),
        );
      }
    }),
  );

const ONBOARDING_ASSET_FILES = [
  "field-lnp-delivery.webp",
  "field-cell-killing.webp",
  "assay-transfection-microscopy.webp",
  "assay-transfection-plot.webp",
  "assay-lnp-binding-microscopy.webp",
  "assay-lnp-binding-plot.webp",
  "assay-killing-death-reporter-microscopy.webp",
  "assay-killing-death-reporter-plot.webp",
  "assay-killing-engagement-microscopy.webp",
  "paper-workflow.webp",
  "paper-pipeline.webp",
] as const;

const onboardingAssetCache = new Map<string, Promise<Uint8Array>>();

const readOnboardingAsset = (filename: string): Promise<Uint8Array> => {
  const cached = onboardingAssetCache.get(filename);
  if (cached !== undefined) return cached;
  const path = fileURLToPath(new URL(`../../../../assets/onboarding/${filename}`, import.meta.url));
  const pending = readFile(path)
    .then((buffer) => new Uint8Array(buffer))
    .catch((cause) => {
      onboardingAssetCache.delete(filename);
      throw cause;
    });
  onboardingAssetCache.set(filename, pending);
  return pending;
};

const onboardingAssetsApi = HttpRouter.use((router) =>
  Effect.gen(function* () {
    for (const filename of ONBOARDING_ASSET_FILES) {
      yield* router.add(
        "GET",
        `/assets/onboarding/${filename}`,
        Effect.tryPromise(() => readOnboardingAsset(filename)).pipe(
          Effect.map((bytes) =>
            HttpServerResponse.uint8Array(bytes, {
              contentType: "image/webp",
              headers: { "cache-control": "public, max-age=3600" },
            }),
          ),
          Effect.catch(() => Effect.succeed(HttpServerResponse.empty({ status: 404 }))),
        ),
      );
    }
  }),
);

const webMcpCatalogApi = HttpRouter.use((router) =>
  router.add(
    "GET",
    WEBMCP_CATALOG_PATH,
    loadNativeWebMcpTools.pipe(Effect.map((catalog) => json(hostedWebMcpTools(catalog)))),
  ),
);

const inferenceStatusApi = (api: ApiShape) =>
  HttpRouter.use((router) =>
    router.add(
      "GET",
      `${API_PREFIX}/inference/health`,
      api.readInferenceStatus().pipe(
        Effect.map((status) => json(status)),
        Effect.catchTag("NativeUnavailable", () =>
          Effect.succeed(
            failure(503, "NativeUnavailable", "The inference status could not be read."),
          ),
        ),
      ),
    ),
  );

export interface FullstackHandlerOptions {
  readonly clientScript?: string | undefined;
  readonly clientStylesheet?: string | undefined;
  readonly clientIcon?: Uint8Array | undefined;
  /** Explicit roots for tests or a host that already resolved its policy. */
  readonly fsRoots?: ReadonlyArray<string> | undefined;
  readonly fsPolicy?: FsRootPolicy | undefined;
}

/** The product page plus its own JSON and binary transport. Never `/app/*`. */
export const makeRoutes = (api: ApiShape, options?: FullstackHandlerOptions) => {
  const fsPolicy =
    options?.fsPolicy ??
    makeFsRootPolicy({
      ...(options?.fsRoots === undefined ? {} : { roots: options.fsRoots }),
    });
  const pages = layerHttp(FullstackApp, {
    routes: FullstackRoute,
    budget: renderBudget,
    document: renderDocument,
  });
  return Layer.mergeAll(
    workspaceApi(api),
    assayApi(api),
    sourceApi(api),
    hostApi(api),
    alignApi(api),
    cropApi(api),
    analysisApi(api),
    tasksApi(api),
    annotateApi(api),
    filesApi(fsPolicy, api),
    frameApi(api),
    clientApi(options),
    onboardingAssetsApi,
    webMcpCatalogApi,
    inferenceStatusApi(api),
    pages,
  ).pipe(Layer.provide(Layer.succeed(FullstackApi, api)));
};

/** Build the slice's Web `Request` handler with one host API instance. */
export const makeHandler = (
  apiLayer: Layer.Layer<FullstackApi>,
  options?: FullstackHandlerOptions,
) =>
  Effect.gen(function* () {
    const api = yield* FullstackApi;
    return HttpRouter.toWebHandler(makeRoutes(api, options));
  }).pipe(Effect.provide(apiLayer));

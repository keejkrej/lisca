import { layerHttp } from "@effect/ui/html/HtmlServerHttp";
import { Context, Effect, Layer, Schema } from "effect";
import { HttpRouter, HttpServerRequest, HttpServerResponse } from "effect/http";

import { renderDocument } from "./document";
import { NativeFullstackApp } from "./app";
import { NativeFullstackRoute } from "./routes";
import { encodeFrame } from "./workspace/frame-bytes";
import { WorkspaceReader } from "./workspace/port";
import { FrameIndexValueSchema, type FrameIndex, type NativeSource } from "./workspace/report";

/** One deadline for the render's Layers and native reads. */
const renderBudget = "2 seconds";

type Reader = Context.Service.Shape<typeof WorkspaceReader>;

const pages = (reader: Reader) =>
  layerHttp(NativeFullstackApp, {
    routes: NativeFullstackRoute,
    budget: renderBudget,
    document: renderDocument,
  }).pipe(Layer.provide(Layer.succeed(WorkspaceReader, reader)));

/**
 * Parse one frame index from the query. A missing index keeps the slice's
 * existing default of `0`; a present but invalid value is rejected instead of
 * being coerced or clamped.
 */
const parseIndex = (params: URLSearchParams, name: string): number | string => {
  const raw = params.get(name);
  if (raw === null) return 0;
  const value = raw.trim() === "" ? Number.NaN : Number(raw);
  return Schema.is(FrameIndexValueSchema)(value)
    ? value
    : `${name} must be an integer from 0 to 4294967295.`;
};

type SourceRequest =
  | { readonly source: NativeSource; readonly frame: FrameIndex }
  | { readonly error: string };

const readSource = (params: URLSearchParams): SourceRequest | undefined => {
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

const workspaceApi = (reader: Reader) =>
  HttpRouter.use((router) =>
    router.add(
      "GET",
      "/native-fullstack/api/workspace",
      Effect.gen(function* () {
        const request = yield* HttpServerRequest.HttpServerRequest;
        const workspacePath = new URL(request.url, "http://localhost").searchParams.get(
          "workspace",
        );
        if (workspacePath === null || workspacePath.trim() === "") {
          return HttpServerResponse.jsonUnsafe(
            {
              _tag: "WorkspaceUnreadable",
              message: "A workspace path is required.",
            },
            { status: 400 },
          );
        }
        return yield* reader.read(workspacePath).pipe(
          Effect.map((report) => HttpServerResponse.jsonUnsafe(report)),
          Effect.catchTags({
            WorkspaceUnreadable: (error) =>
              Effect.succeed(
                HttpServerResponse.jsonUnsafe(
                  { _tag: error._tag, message: error.reason },
                  { status: 422 },
                ),
              ),
            NativeUnavailable: (error) =>
              Effect.succeed(
                HttpServerResponse.jsonUnsafe(
                  { _tag: error._tag, message: error.reason },
                  { status: 503 },
                ),
              ),
          }),
        );
      }),
    ),
  );

const frameApi = (reader: Reader) =>
  HttpRouter.use((router) =>
    router.add(
      "GET",
      "/native-fullstack/api/frame",
      Effect.gen(function* () {
        const request = yield* HttpServerRequest.HttpServerRequest;
        const request_ = readSource(new URL(request.url, "http://localhost").searchParams);
        if (request_ === undefined) {
          return HttpServerResponse.jsonUnsafe(
            {
              _tag: "FrameUnreadable",
              message: "A source kind and path are required.",
            },
            { status: 400 },
          );
        }
        if ("error" in request_) {
          return HttpServerResponse.jsonUnsafe(
            {
              _tag: "FrameUnreadable",
              message: request_.error,
            },
            { status: 422 },
          );
        }
        return yield* reader.loadFrame(request_.source, request_.frame).pipe(
          Effect.map((frame) =>
            HttpServerResponse.uint8Array(encodeFrame(frame), {
              contentType: "application/octet-stream",
            }),
          ),
          Effect.catchTags({
            FrameUnreadable: (error) =>
              Effect.succeed(
                HttpServerResponse.jsonUnsafe(
                  { _tag: error._tag, message: error.reason },
                  { status: 422 },
                ),
              ),
            NativeUnavailable: (error) =>
              Effect.succeed(
                HttpServerResponse.jsonUnsafe(
                  { _tag: error._tag, message: error.reason },
                  { status: 503 },
                ),
              ),
          }),
        );
      }),
    ),
  );

/**
 * The slice's routes: the server-rendered page plus its own browser-facing
 * JSON and binary transport. Neither touches the Axum `/app/*` API.
 */
export const makeRoutes = (reader: Reader) =>
  Layer.mergeAll(workspaceApi(reader), frameApi(reader), pages(reader));

/**
 * Builds the slice's Web `Request` handler with one `WorkspaceReader`.
 *
 * The reader is built once, from the caller's Layer, and shared by the
 * server render and the transport.
 */
export const makeHandler = (readerLayer: Layer.Layer<WorkspaceReader, never, never>) =>
  Effect.gen(function* () {
    const reader = yield* WorkspaceReader;
    return HttpRouter.toWebHandler(makeRoutes(reader));
  }).pipe(Effect.provide(readerLayer));

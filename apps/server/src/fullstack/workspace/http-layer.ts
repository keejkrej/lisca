import { Effect, Layer, Option, Schema } from "effect";
import { HttpClient, HttpClientRequest, HttpClientResponse } from "effect/http";

import { decodeFrameEffect } from "./frame-bytes";
import { WorkspaceReader } from "./port";
import {
  FrameIndexSchema,
  FrameUnreadable,
  WorkspaceReportSchema,
  WorkspaceUnreadable,
  type FrameIndex,
  type NativeSource,
  type WorkspaceReport,
} from "./report";

/** The JSON body the transport answers a failed read with. */
export const WorkspaceTransportErrorSchema = Schema.Struct({
  _tag: Schema.String,
  message: Schema.String,
});

export type WorkspaceTransportError = typeof WorkspaceTransportErrorSchema.Type;

const frameParams = (source: NativeSource, frame: FrameIndex): Record<string, string> => ({
  kind: source.kind,
  path: source.path,
  ...(source.subfolderTemplate === undefined
    ? {}
    : { subfolderTemplate: source.subfolderTemplate }),
  ...(source.filenameTemplate === undefined ? {} : { filenameTemplate: source.filenameTemplate }),
  pos: String(frame.pos),
  channel: String(frame.channel),
  time: String(frame.time),
  z: String(frame.z),
});

/**
 * The browser-facing transport for the slice: the same `WorkspaceReader`
 * port, answered by the slice's own JSON and binary endpoints under
 * `/native-fullstack`.
 *
 * It is not a mirror of the Rust OpenAPI surface; it carries only what this
 * page reads. A browser build provides it instead of `layerNative`.
 */
export const layerHttp = (
  baseUrl: string,
): Layer.Layer<WorkspaceReader, never, HttpClient.HttpClient> =>
  Layer.effect(
    WorkspaceReader,
    Effect.map(HttpClient.HttpClient, (client) => {
      const http = client.pipe(
        HttpClient.mapRequestInput(HttpClientRequest.prependUrl(baseUrl.replace(/\/+$/, ""))),
      );

      const readError = (response: HttpClientResponse.HttpClientResponse) =>
        HttpClientResponse.schemaBodyJson(WorkspaceTransportErrorSchema)(response).pipe(
          Effect.map((body) => body.message),
        );

      const read = (workspacePath: string): Effect.Effect<WorkspaceReport, WorkspaceUnreadable> =>
        http
          .get("/native-fullstack/api/workspace", {
            urlParams: { workspace: workspacePath },
          })
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? HttpClientResponse.schemaBodyJson(WorkspaceReportSchema)(response).pipe(
                    Effect.mapError(
                      () =>
                        new WorkspaceUnreadable({
                          workspacePath,
                          reason: "The workspace service returned an unreadable report.",
                        }),
                    ),
                  )
                : readError(response).pipe(
                    Effect.mapError(
                      () =>
                        new WorkspaceUnreadable({
                          workspacePath,
                          reason: `The workspace service failed with status ${response.status}.`,
                        }),
                    ),
                    Effect.flatMap((message) =>
                      Effect.fail(
                        new WorkspaceUnreadable({
                          workspacePath,
                          reason: message,
                        }),
                      ),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof WorkspaceUnreadable
                ? cause
                : new WorkspaceUnreadable({
                    workspacePath,
                    reason: "The workspace service is unreachable.",
                  }),
            ),
          );

      const loadFrame = (source: NativeSource, frame: FrameIndex) => {
        const index = Schema.decodeUnknownOption(FrameIndexSchema)(frame);
        if (Option.isNone(index)) {
          return Effect.fail(
            new FrameUnreadable({
              sourcePath: source.path,
              reason: "The frame index must be four u32 values: pos, channel, time, and z.",
            }),
          );
        }
        return http
          .get("/native-fullstack/api/frame", {
            urlParams: frameParams(source, index.value),
          })
          .pipe(
            Effect.flatMap((response) =>
              response.status === 200
                ? response.arrayBuffer.pipe(
                    Effect.flatMap((body) => decodeFrameEffect(source.path, body)),
                  )
                : readError(response).pipe(
                    Effect.flatMap((message) =>
                      Effect.fail(
                        new FrameUnreadable({
                          sourcePath: source.path,
                          reason: message,
                        }),
                      ),
                    ),
                  ),
            ),
            Effect.mapError((cause) =>
              cause instanceof FrameUnreadable
                ? cause
                : new FrameUnreadable({
                    sourcePath: source.path,
                    reason: "The frame service is unreachable.",
                  }),
            ),
          );
      };

      return WorkspaceReader.of({ read, loadFrame });
    }),
  );

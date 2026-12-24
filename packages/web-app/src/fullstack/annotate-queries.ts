import { Query } from "@effect/ui";
import { Effect, Schema } from "effect";

import { FullstackApi } from "./api";
import {
  AnnotateUnavailable,
  NativeUnavailable,
  MeasuredFrameSchema,
  type MeasuredFrame,
} from "./types";
import { publishedTraces, validTraceAxes } from "./trace-inspection";

export class ReadRoiWorkspace extends Query.Service<ReadRoiWorkspace>()(
  "fullstack/ReadRoiWorkspace",
  {
    args: { workspacePath: Schema.String },
    success: Schema.Unknown,
    error: Schema.Union([AnnotateUnavailable, NativeUnavailable]),
    staleTime: "5 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.scanRoiWorkspace(workspacePath);
    }),
  );
}

// Do not reuse the scan cached while viewing a different run. A measured
// frame link must still match the completed run and the current crop axes.
export class ReadMeasuredScan extends Query.Service<ReadMeasuredScan>()(
  "fullstack/ReadMeasuredScan",
  {
    args: { workspacePath: Schema.String, frame: MeasuredFrameSchema },
    success: Schema.Unknown,
    error: Schema.Never,
    staleTime: "0 millis",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({
        workspacePath,
        frame,
      }: {
        readonly workspacePath: string;
        readonly frame: MeasuredFrame;
      }) =>
        Effect.gen(function* () {
          const scan = yield* api.scanRoiWorkspace(workspacePath);
          const progress = yield* api.analysisLatest(workspacePath);
          if (progress?.requestId !== frame.run) return null;
          const files = publishedTraces(workspacePath, progress, frame.sample, frame.pos);
          const position = scan.positions.find((value) => value.pos === frame.pos);
          return files &&
            position &&
            validTraceAxes(position, files) &&
            files.channels.some((entry) => entry.channel === frame.channel) &&
            position.times.includes(frame.time)
            ? scan
            : null;
        }).pipe(Effect.catch(() => Effect.succeed(null)));
    }),
  );
}

export class ReadAnnotationLabels extends Query.Service<ReadAnnotationLabels>()(
  "fullstack/ReadAnnotationLabels",
  {
    args: { workspacePath: Schema.String },
    success: Schema.Array(Schema.Unknown),
    error: Schema.Union([AnnotateUnavailable, NativeUnavailable]),
    staleTime: "5 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.listAnnotationLabels(workspacePath);
    }),
  );
}

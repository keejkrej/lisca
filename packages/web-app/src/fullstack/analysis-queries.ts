import { Query } from "@effect/ui";
import { Effect, Schema } from "effect";

import { FullstackApi } from "./api";
import { AnalysisUnavailable, NativeUnavailable, TaskUnavailable } from "./types";

export class ReadAnalysisLatest extends Query.Service<ReadAnalysisLatest>()(
  "fullstack/ReadAnalysisLatest",
  {
    args: { workspacePath: Schema.String },
    success: Schema.Unknown,
    error: Schema.Union([AnalysisUnavailable, NativeUnavailable]),
    staleTime: "1 second",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.analysisLatest(workspacePath);
    }),
  );
}

export class ReadAnalysisResults extends Query.Service<ReadAnalysisResults>()(
  "fullstack/ReadAnalysisResults",
  {
    args: { workspacePath: Schema.String },
    success: Schema.Unknown,
    error: Schema.Union([AnalysisUnavailable, NativeUnavailable]),
    staleTime: "2 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.analysisResults(workspacePath);
    }),
  );
}

export class ReadAnalysisManifest extends Query.Service<ReadAnalysisManifest>()(
  "fullstack/ReadAnalysisManifest",
  {
    args: { workspacePath: Schema.String },
    success: Schema.Unknown,
    error: Schema.Union([AnalysisUnavailable, NativeUnavailable]),
    staleTime: "5 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.analysisManifest(workspacePath);
    }),
  );
}

export class ReadExcludedRois extends Query.Service<ReadExcludedRois>()(
  "fullstack/ReadExcludedRois",
  {
    args: { workspacePath: Schema.String },
    success: Schema.Unknown,
    error: Schema.Union([AnalysisUnavailable, NativeUnavailable]),
    staleTime: "2 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.readExcludedRois(workspacePath);
    }),
  );
}

export class ReadTasks extends Query.Service<ReadTasks>()("fullstack/ReadTasks", {
  args: {},
  success: Schema.Array(Schema.Unknown),
  error: Schema.Union([TaskUnavailable, NativeUnavailable]),
  staleTime: "1 second",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return () => api.listTasks();
    }),
  );
}

export class ReadTaskDetail extends Query.Service<ReadTaskDetail>()("fullstack/ReadTaskDetail", {
  args: { taskId: Schema.String },
  success: Schema.Unknown,
  error: Schema.Union([TaskUnavailable, NativeUnavailable]),
  staleTime: "1 second",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ taskId }: { readonly taskId: string }) => api.task(taskId);
    }),
  );
}

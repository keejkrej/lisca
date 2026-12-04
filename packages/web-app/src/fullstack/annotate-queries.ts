import { Query } from "@effect/ui";
import { Effect, Schema } from "effect";

import { FullstackApi } from "./api";
import { AnnotateUnavailable, NativeUnavailable } from "./types";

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

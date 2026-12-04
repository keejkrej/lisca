import { Query } from "@effect/ui";
import { Effect, Schema } from "effect";

import { FullstackApi } from "./api";
import {
  AlignUnreadable,
  CropProgressSchema,
  CropUnavailable,
  NativeUnavailable,
  SavedAlignStateSchema,
} from "./types";

export class ReadSavedBboxPositions extends Query.Service<ReadSavedBboxPositions>()(
  "fullstack/ReadSavedBboxPositions",
  {
    args: { workspacePath: Schema.String },
    success: Schema.Array(Schema.Number),
    error: Schema.Union([AlignUnreadable, NativeUnavailable]),
    staleTime: "2 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.listSavedBboxPositions(workspacePath);
    }),
  );
}

export class ReadAlignState extends Query.Service<ReadAlignState>()("fullstack/ReadAlignState", {
  args: { workspacePath: Schema.String, pos: Schema.Number },
  success: Schema.NullOr(SavedAlignStateSchema),
  error: Schema.Union([AlignUnreadable, NativeUnavailable]),
  staleTime: "2 seconds",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath, pos }: { readonly workspacePath: string; readonly pos: number }) =>
        api.loadAlignState(workspacePath, pos);
    }),
  );
}

export class ReadCropLatest extends Query.Service<ReadCropLatest>()("fullstack/ReadCropLatest", {
  args: { workspacePath: Schema.String },
  success: Schema.NullOr(CropProgressSchema),
  error: Schema.Union([CropUnavailable, NativeUnavailable]),
  staleTime: "1 second",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.cropLatest(workspacePath);
    }),
  );
}

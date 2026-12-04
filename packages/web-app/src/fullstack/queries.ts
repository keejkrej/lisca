import { Query } from "@effect/ui";
import { Effect, Schema } from "effect";

import { FullstackApi } from "./api";
import {
  AssayDocumentSchema,
  AssayUnreadable,
  NativeUnavailable,
  SourceInspectionSchema,
  SourceUnreadable,
  WorkspaceOverviewSchema,
  WorkspaceUnreadable,
} from "./types";

export class ReadWorkspaceOverview extends Query.Service<ReadWorkspaceOverview>()(
  "fullstack/ReadWorkspaceOverview",
  {
    args: { workspacePath: Schema.String },
    success: WorkspaceOverviewSchema,
    error: Schema.Union([WorkspaceUnreadable, NativeUnavailable]),
    staleTime: "30 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.readWorkspace(workspacePath);
    }),
  );
}

export class ReadAssayDocument extends Query.Service<ReadAssayDocument>()(
  "fullstack/ReadAssayDocument",
  {
    args: { workspacePath: Schema.String },
    success: AssayDocumentSchema,
    error: Schema.Union([AssayUnreadable, NativeUnavailable]),
    staleTime: "5 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath }: { readonly workspacePath: string }) =>
        api.readAssayDocument(workspacePath);
    }),
  );
}

export class ReadSourceInspection extends Query.Service<ReadSourceInspection>()(
  "fullstack/ReadSourceInspection",
  {
    args: {
      kind: Schema.String,
      path: Schema.String,
      subfolderTemplate: Schema.NullOr(Schema.String),
      filenameTemplate: Schema.NullOr(Schema.String),
    },
    success: SourceInspectionSchema,
    error: Schema.Union([SourceUnreadable, NativeUnavailable]),
    staleTime: "30 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({
        kind,
        path,
        subfolderTemplate,
        filenameTemplate,
      }: {
        readonly kind: string;
        readonly path: string;
        readonly subfolderTemplate: string | null;
        readonly filenameTemplate: string | null;
      }) =>
        api.inspectSource({
          kind,
          path,
          ...(subfolderTemplate === null ? {} : { subfolderTemplate }),
          ...(filenameTemplate === null ? {} : { filenameTemplate }),
        });
    }),
  );
}

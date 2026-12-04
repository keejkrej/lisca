import { Command } from "@effect/ui";
import { Effect, Schema } from "effect";

import { FullstackApi } from "./api";
import { MetadataMessage } from "./messages";

export class SaveAssay extends Command.Service<SaveAssay>()("fullstack/SaveAssay", {
  args: { workspacePath: Schema.String, json: Schema.String },
  success: MetadataMessage,
  mode: "queue",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ workspacePath, json }: { readonly workspacePath: string; readonly json: string }) =>
        api.saveAssayDocument(workspacePath, json).pipe(
          Effect.match({
            onSuccess: () => MetadataMessage.SavedAssay({ path: workspacePath }),
            onFailure: (error) => MetadataMessage.FailedSave({ reason: error.reason }),
          }),
        );
    }),
  );
}

export class ListHostDirectory extends Command.Service<ListHostDirectory>()(
  "fullstack/ListHostDirectory",
  {
    args: { path: Schema.NullOr(Schema.String) },
    success: MetadataMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ path }: { readonly path: string | null }) =>
        api.listDirectory(path).pipe(
          Effect.match({
            onSuccess: (directory) => MetadataMessage.DirectoryListed({ directory }),
            onFailure: (error) => MetadataMessage.DirectoryFailed({ reason: error.reason }),
          }),
        );
    }),
  );
}

export class CreateHostDirectory extends Command.Service<CreateHostDirectory>()(
  "fullstack/CreateHostDirectory",
  {
    args: { parentPath: Schema.String, name: Schema.String },
    success: MetadataMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ parentPath, name }: { readonly parentPath: string; readonly name: string }) =>
        api.createDirectory(parentPath, name).pipe(
          Effect.match({
            onSuccess: (result) => MetadataMessage.DirectoryCreated({ path: result.path }),
            onFailure: (error) => MetadataMessage.DirectoryFailed({ reason: error.reason }),
          }),
        );
    }),
  );
}

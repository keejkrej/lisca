import { Command } from "@effect/ui";
import { Effect, Schema } from "effect";

import { FullstackApi } from "./api";
import { MetadataMessage } from "./messages";
import { ReadAssayDocument } from "./queries";

export class SaveAssay extends Command.Service<SaveAssay>()("fullstack/SaveAssay", {
  args: { workspacePath: Schema.String, json: Schema.String, checkDestination: Schema.Boolean },
  success: MetadataMessage,
  mode: "queue",
  invalidates: ({ workspacePath }) => [ReadAssayDocument.entry({ workspacePath })],
  writes: (result) =>
    MetadataMessage.is("SavedAssay")(result)
      ? [ReadAssayDocument.set({ workspacePath: result.document.path }, result.document)]
      : [],
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({
        workspacePath,
        json,
        checkDestination,
      }: {
        readonly workspacePath: string;
        readonly json: string;
        readonly checkDestination: boolean;
      }) =>
        Effect.gen(function* () {
          if (checkDestination) {
            const existing = yield* api.readAssayDocument(workspacePath);
            if (existing.json !== "")
              return MetadataMessage.OverwriteRequired({ workspacePath, json });
          }
          const { path, summary } = yield* api.saveAssayDocument(workspacePath, json);
          return MetadataMessage.SavedAssay({
            document: { version: 1, path, valid: true, errors: [], json, summary },
          });
        }).pipe(
          Effect.catch((error) =>
            Effect.succeed(MetadataMessage.FailedSave({ reason: error.reason })),
          ),
        );
    }),
  );
}

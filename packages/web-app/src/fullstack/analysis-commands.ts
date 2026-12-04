import { Command } from "@effect/ui";
import { Effect, Schema } from "effect";

import { AnalysisMessage } from "./analysis-messages";
import { FullstackApi } from "./api";

export class StartAnalysis extends Command.Service<StartAnalysis>()("fullstack/StartAnalysis", {
  args: { workspacePath: Schema.String, requestId: Schema.String },
  success: AnalysisMessage,
  mode: "queue",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: { readonly workspacePath: string; readonly requestId: string }) =>
        api.startAnalysis(args.workspacePath, args.requestId).pipe(
          Effect.map((progress) => AnalysisMessage.Started({ progress })),
          Effect.catch((error) =>
            Effect.succeed(AnalysisMessage.StartFailed({ reason: error.reason })),
          ),
        );
    }),
  );
}

export class TaskCommand extends Command.Service<TaskCommand>()("fullstack/TaskCommand", {
  args: { command: Schema.String, id: Schema.String },
  success: AnalysisMessage,
  mode: "queue",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: { readonly command: string; readonly id: string }) => {
        const run =
          args.command === "cancel"
            ? api.cancelTask(args.id)
            : args.command === "dismiss"
              ? api.dismissTask(args.id)
              : args.command === "cancelStep"
                ? api.cancelStep(args.id)
                : api.retryStep(args.id);
        return run.pipe(
          Effect.map((detail) => AnalysisMessage.TaskCommandDone({ detail })),
          Effect.catch((error) =>
            Effect.succeed(AnalysisMessage.TaskCommandFailed({ reason: error.reason })),
          ),
        );
      };
    }),
  );
}

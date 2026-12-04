import { Command } from "@effect/ui";
import { Effect, Schema } from "effect";

import { AnnotateMessage } from "./annotate-messages";
import { FullstackApi } from "./api";

export class SaveAnnotationLabels extends Command.Service<SaveAnnotationLabels>()(
  "fullstack/SaveAnnotationLabels",
  {
    args: { workspacePath: Schema.String, labels: Schema.Array(Schema.Unknown) },
    success: AnnotateMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: { readonly workspacePath: string; readonly labels: ReadonlyArray<unknown> }) =>
        api.saveAnnotationLabels(args.workspacePath, args.labels as never).pipe(
          Effect.map((labels) => AnnotateMessage.LabelsSaved({ labels })),
          Effect.catch((error) =>
            Effect.succeed(AnnotateMessage.LabelsFailed({ reason: error.reason })),
          ),
        );
    }),
  );
}

export class SaveRoiAnnotation extends Command.Service<SaveRoiAnnotation>()(
  "fullstack/SaveRoiAnnotation",
  {
    args: {
      workspacePath: Schema.String,
      frame: Schema.Unknown,
      classificationLabelId: Schema.NullOr(Schema.String),
      mask: Schema.Unknown,
    },
    success: AnnotateMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: {
        readonly workspacePath: string;
        readonly frame: unknown;
        readonly classificationLabelId: string | null;
        readonly mask: unknown;
      }) => {
        const annotation = {
          ...(args.classificationLabelId === null
            ? {}
            : { classificationLabelId: args.classificationLabelId }),
          ...(args.mask === null
            ? {}
            : { mask: args.mask as { width: number; height: number; bytes: Uint8Array } }),
        };
        return api.saveRoiAnnotation(args.workspacePath, args.frame as never, annotation).pipe(
          Effect.map(() => AnnotateMessage.AnnotationSaved()),
          Effect.catch((error) =>
            Effect.succeed(AnnotateMessage.AnnotationFailed({ reason: error.reason })),
          ),
        );
      };
    }),
  );
}

export class SmartSegment extends Command.Service<SmartSegment>()("fullstack/SmartSegment", {
  args: {
    workspacePath: Schema.String,
    frame: Schema.Unknown,
    points: Schema.Array(Schema.Unknown),
  },
  success: AnnotateMessage,
  mode: "queue",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: {
        readonly workspacePath: string;
        readonly frame: unknown;
        readonly points: ReadonlyArray<unknown>;
      }) =>
        api.smartSegment(args.workspacePath, args.frame as never, args.points as never).pipe(
          Effect.map((result) =>
            AnnotateMessage.SmartSegmentReady({
              width: result.width,
              height: result.height,
              mask: result.mask,
            }),
          ),
          Effect.catch((error) =>
            Effect.succeed(AnnotateMessage.SmartSegmentFailed({ reason: error.reason })),
          ),
        );
    }),
  );
}

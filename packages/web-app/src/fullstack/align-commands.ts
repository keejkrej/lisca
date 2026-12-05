import { Command } from "@effect/ui";
import { Effect, Schema } from "effect";

import { AlignMessage } from "./align-messages";
import { ReadAlignState, ReadSavedBboxPositions } from "./align-queries";
import { FullstackApi } from "./api";
import {
  CropPositionSchema,
  CropProgressSchema,
  DetectGridResultSchema,
  SaveBboxResultSchema,
} from "./types";

export class DetectAlignGrid extends Command.Service<DetectAlignGrid>()(
  "fullstack/DetectAlignGrid",
  {
    args: {
      source: Schema.Any,
      frame: Schema.Any,
      shape: Schema.NullOr(Schema.String),
    },
    success: AlignMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: {
        readonly source: Parameters<typeof api.detectGrid>[0]["source"];
        readonly frame: Parameters<typeof api.detectGrid>[0]["frame"];
        readonly shape: string | null;
      }) =>
        api
          .detectGrid({
            source: args.source,
            frame: args.frame,
            ...(args.shape === null ? {} : { shape: args.shape }),
          })
          .pipe(
            Effect.map((result) => AlignMessage.Detected({ result })),
            Effect.catch((error) =>
              Effect.succeed(AlignMessage.DetectFailed({ reason: error.reason })),
            ),
          );
    }),
  );
}

export class SaveAlignBbox extends Command.Service<SaveAlignBbox>()("fullstack/SaveAlignBbox", {
  args: {
    workspacePath: Schema.String,
    pos: Schema.Number,
    csv: Schema.String,
    grid: Schema.Any,
    excludedPatterns: Schema.Any,
    drift: Schema.Any,
    overwrite: Schema.Boolean,
  },
  success: AlignMessage,
  mode: "queue",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: {
        readonly workspacePath: string;
        readonly pos: number;
        readonly csv: string;
        readonly grid: Parameters<typeof api.saveBbox>[0]["alignState"]["grid"];
        readonly excludedPatterns: ReadonlyArray<{ readonly i: number; readonly j: number }>;
        readonly drift: Parameters<typeof api.saveBbox>[0]["alignState"]["drift"];
        readonly overwrite: boolean;
      }) =>
        api
          .saveBbox({
            workspacePath: args.workspacePath,
            pos: args.pos,
            csv: args.csv,
            overwrite: args.overwrite,
            alignState: {
              grid: args.grid,
              excludedPatterns: args.excludedPatterns,
              ...(args.drift === undefined ? {} : { drift: args.drift }),
            },
          })
          .pipe(
            Effect.tap(() =>
              Effect.all([
                ReadAlignState.invalidate({ workspacePath: args.workspacePath, pos: args.pos }),
                ReadSavedBboxPositions.invalidate({ workspacePath: args.workspacePath }),
              ]),
            ),
            Effect.map((result) => AlignMessage.SavedBbox({ result })),
            Effect.catch((error) =>
              Effect.succeed(AlignMessage.SaveFailed({ reason: error.reason })),
            ),
          );
    }),
  );
}

export class InspectAlignCrop extends Command.Service<InspectAlignCrop>()(
  "fullstack/InspectAlignCrop",
  {
    args: {
      workspacePath: Schema.String,
      positions: Schema.NonEmptyArray(Schema.Int),
    },
    success: AlignMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: {
        readonly workspacePath: string;
        readonly positions: readonly [number, ...number[]];
      }) =>
        Effect.gen(function* () {
          const saved = new Set(yield* api.listSavedBboxPositions(args.workspacePath));
          const missing = args.positions.filter((pos) => !saved.has(pos));
          if (missing.length > 0) return AlignMessage.CropUnaligned({ positions: missing });
          const workspace = yield* api.readWorkspace(args.workspacePath);
          const existing = new Set(workspace.roiPositions);
          return AlignMessage.CropInspected({
            positions: args.positions.map((pos) => ({ pos, roiExists: existing.has(pos) })),
          });
        }).pipe(
          Effect.catch((error) =>
            Effect.succeed(AlignMessage.CropInspectFailed({ reason: error.reason })),
          ),
        );
    }),
  );
}

export class StartAlignCrop extends Command.Service<StartAlignCrop>()("fullstack/StartAlignCrop", {
  args: {
    workspacePath: Schema.String,
    source: Schema.Any,
    positions: Schema.Array(Schema.Number),
    requestId: Schema.String,
    overwrite: Schema.Boolean,
  },
  success: AlignMessage,
  mode: "queue",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: {
        readonly workspacePath: string;
        readonly source: Parameters<typeof api.startCrop>[0]["source"];
        readonly positions: ReadonlyArray<number>;
        readonly requestId: string;
        readonly overwrite: boolean;
      }) =>
        api
          .startCrop({
            workspacePath: args.workspacePath,
            source: args.source,
            positions: [...args.positions],
            requestId: args.requestId,
            overwrite: args.overwrite,
          })
          .pipe(
            Effect.map((result) => AlignMessage.CropStarted({ requestId: result.requestId })),
            Effect.catch((error) =>
              Effect.succeed(AlignMessage.CropStartFailed({ reason: error.reason })),
            ),
          );
    }),
  );
}

export class CancelAlignCrop extends Command.Service<CancelAlignCrop>()(
  "fullstack/CancelAlignCrop",
  {
    args: { requestId: Schema.String },
    success: AlignMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({ requestId }: { readonly requestId: string }) =>
        api.cancelCrop(requestId).pipe(
          Effect.map((progress) =>
            progress === null
              ? AlignMessage.CropCancelled()
              : AlignMessage.CropProgressed({ progress }),
          ),
          Effect.catch((error) =>
            Effect.succeed(AlignMessage.CropProgressFailed({ reason: error.reason })),
          ),
        );
    }),
  );
}

// Keep the schemas referenced so the command modules and their DTOs stay in one graph.
void DetectGridResultSchema;
void SaveBboxResultSchema;
void CropPositionSchema;
void CropProgressSchema;

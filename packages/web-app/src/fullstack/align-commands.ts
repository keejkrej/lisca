import { Command } from "@effect/ui";
import { Effect, Schema } from "effect";

import { AlignMessage } from "./align-messages";
import { ReadAlignState, ReadCropLatest, ReadSavedBboxPositions } from "./align-queries";
import { ReadRoiWorkspace } from "./annotate-queries";
import { FullstackApi } from "./api";
import {
  CropPositionSchema,
  CropProgressSchema,
  type CropProgress,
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
  invalidates: ({ workspacePath }) => [
    ReadCropLatest.entry({ workspacePath }),
    ReadRoiWorkspace.entry({ workspacePath }),
  ],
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
            Effect.map((result) =>
              AlignMessage.CropStarted({
                submittedId: args.requestId,
                requestId: result.requestId,
              }),
            ),
            Effect.catch((error) =>
              Effect.succeed(
                AlignMessage.CropStartFailed({ submittedId: args.requestId, reason: error.reason }),
              ),
            ),
          );
    }),
  );
}

export const activeCropId = (progress: CropProgress | null) =>
  progress?.status === "queued" || progress?.status === "running" ? progress.requestId : null;

// A cancel response can arrive before the first poll, even after the crop finished.
export function cropProgressMessage(
  workspacePath: string,
  requestId: string,
  progress: CropProgress | null,
) {
  const message =
    progress === null
      ? AlignMessage.CropMissing({ requestId })
      : AlignMessage.CropProgressed({ progress });
  if (progress !== null && (progress.requestId !== requestId || activeCropId(progress) !== null)) {
    return Effect.succeed(message);
  }
  return Effect.all([
    ReadRoiWorkspace.invalidate({ workspacePath }),
    ReadCropLatest.invalidate({ workspacePath }),
  ]).pipe(Effect.as(message));
}

export class CancelAlignCrop extends Command.Service<CancelAlignCrop>()(
  "fullstack/CancelAlignCrop",
  {
    args: { workspacePath: Schema.String, requestId: Schema.String },
    success: AlignMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return ({
        workspacePath,
        requestId,
      }: {
        readonly workspacePath: string;
        readonly requestId: string;
      }) =>
        api.cancelCrop(requestId).pipe(
          Effect.flatMap((progress) => cropProgressMessage(workspacePath, requestId, progress)),
          Effect.catch((error) =>
            Effect.succeed(
              AlignMessage.CropProgressFailed({
                requestId,
                reason: `Could not cancel crop. ${error.reason}`,
              }),
            ),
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

import { Subscription } from "@effect/ui";
import type { ContrastWindow } from "@lisca/contracts";
import { defaultContrastDomain, orderedContrastWindow, type FrameResult } from "@lisca/utils";
import { Effect, Option, Stream, type Context } from "effect";

import { AnnotateMessage } from "./annotate-messages";
import { FullstackApi } from "./api";
import type { LoadedFrame, RoiFrameIndex, RoiWorkspaceScan } from "./types";

export type AnnotationComparisonTile = {
  readonly frame: LoadedFrame | null;
  readonly labelId: string | null;
  readonly labelUnavailable: boolean;
};

export function comparisonContrastFrame(
  tiles: readonly AnnotationComparisonTile[],
  contrast: ContrastWindow | null,
): FrameResult | null {
  let first: LoadedFrame | null = null;
  let min = Infinity;
  let max = -Infinity;
  for (const { frame } of tiles) {
    if (frame === null) continue;
    first ??= frame;
    min = Math.min(min, frame.contrastMin);
    max = Math.max(max, frame.contrastMax);
  }
  if (first === null) return null;
  const domain = orderedContrastWindow({ min, max }, defaultContrastDomain("uint16"));
  return {
    width: first.width,
    height: first.height,
    pixels: first.pixels,
    pixelType: "uint16",
    suggestedContrast: domain,
    contrastDomain: {
      min: Math.min(domain.min, contrast?.min ?? domain.min, contrast?.max ?? domain.max),
      max: Math.max(domain.max, contrast?.min ?? domain.min, contrast?.max ?? domain.max),
    },
  };
}

export function annotationComparisonPage(
  scan: RoiWorkspaceScan,
  selection: RoiFrameIndex,
  columns: 4 | 5,
  requestedPage: number | null,
) {
  const { channel, time, z } = selection;
  const frames = scan.positions.flatMap(({ pos, rois, channels, times, zSlices }) =>
    channels.includes(channel) && times.includes(time) && zSlices.includes(z)
      ? rois.map(({ roi }) => ({ pos, roi, channel, time, z }))
      : [],
  );
  const pageSize = columns * columns;
  const selectedIndex = frames.findIndex(
    ({ pos, roi }) => pos === selection.pos && roi === selection.roi,
  );
  const lastPage = Math.max(0, Math.ceil(frames.length / pageSize) - 1);
  const selectedPage = Math.floor(selectedIndex / pageSize);
  const page = Math.max(0, Math.min(lastPage, requestedPage ?? selectedPage));
  const start = page * pageSize;
  const visible = frames.slice(start, start + pageSize);
  return {
    frames: visible,
    key: JSON.stringify(visible),
    page,
    lastPage,
    start,
    total: frames.length,
  };
}

function loadAnnotationComparison(
  api: Context.Service.Shape<typeof FullstackApi>,
  workspacePath: string,
  frames: readonly RoiFrameIndex[],
) {
  return Effect.forEach(
    frames,
    (index) =>
      Effect.all(
        [
          Effect.option(api.loadRoiFrame(workspacePath, index)),
          Effect.option(api.loadRoiAnnotation(workspacePath, index)),
        ],
        { concurrency: 2 },
      ).pipe(
        Effect.map(([frame, result]): AnnotationComparisonTile => ({
          frame: Option.getOrNull(frame),
          labelId: Option.getOrNull(result)?.annotation.classificationLabelId ?? null,
          labelUnavailable: Option.isNone(result),
        })),
      ),
    { concurrency: 4 },
  );
}

export function subscribeAnnotationComparison(
  workspacePath: string,
  page: { readonly key: string; readonly frames: readonly RoiFrameIndex[] } | null,
) {
  return (
    page !== null &&
    page.frames.length > 0 &&
    Subscription.make("annotate-comparison", [workspacePath, page.key] as const, ([path, key]) =>
      Stream.fromEffect(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          const tiles = yield* loadAnnotationComparison(api, path, page.frames);
          return AnnotateMessage.ComparisonLoaded({ key, tiles });
        }),
      ),
    )
  );
}

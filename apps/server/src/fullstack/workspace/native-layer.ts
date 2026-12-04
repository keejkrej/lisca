import { Effect, Layer, Schema } from "effect";

import { WorkspaceReader } from "./port";
import {
  FrameUnreadable,
  NativeUnavailable,
  WorkspaceUnreadable,
  type FrameIndex,
  type LoadedFrame,
  type NativeSource,
  type WorkspaceReport,
} from "./report";

/**
 * The `@lisca/native` operations this slice calls. The core owns workspace
 * reading, `assay.json` parsing, stage detection, and frame decoding; this
 * adapter only validates the values and renames optionals.
 */
interface NativeBinding {
  readonly openWorkspace: (workspacePath: string) => unknown;
  readonly loadFrame: (source: unknown, frame: unknown) => unknown;
}

/**
 * The package name is built at runtime so this package type-checks and its
 * tests run before `@lisca/native` has been built. Every returned value is
 * still validated by Schema, so the seam stays typed.
 */
const nativeSpecifier = ["@lisca", "native"].join("/");

const PANIC = /panicked at|RUST_BACKTRACE|stack backtrace|^\s+at .+:\d+:\d+/m;

/**
 * The first line of a core failure, with panics and stacks replaced by one
 * plain sentence. Never forwards a Rust panic or a JS stack to a person.
 */
export const readableReason = (cause: unknown): string => {
  const raw = cause instanceof Error ? cause.message : typeof cause === "string" ? cause : "";
  const firstLine = raw.split("\n")[0]?.trim() ?? "";
  if (firstLine === "" || PANIC.test(raw)) {
    return "The native core could not complete this operation.";
  }
  return firstLine.replace(/^Error:\s*/i, "").slice(0, 300);
};

const lookup = (
  module: Record<string, unknown>,
  names: ReadonlyArray<string>,
): ((...args: ReadonlyArray<unknown>) => unknown) | undefined => {
  for (const name of names) {
    const candidate = module[name];
    if (typeof candidate === "function") {
      return candidate.bind(module) as (...args: ReadonlyArray<unknown>) => unknown;
    }
  }
  return undefined;
};

const findBinding = (module: unknown): NativeBinding | undefined => {
  const root =
    typeof module === "object" && module !== null ? (module as Record<string, unknown>) : undefined;
  if (root === undefined) return undefined;
  const surfaces = [root, root["default"]].filter(
    (value): value is Record<string, unknown> => typeof value === "object" && value !== null,
  );
  for (const surface of surfaces) {
    const openWorkspace = lookup(surface, ["openWorkspace", "open_workspace"]);
    const loadFrame = lookup(surface, ["loadFrame", "load_frame"]);
    if (openWorkspace !== undefined && loadFrame !== undefined) {
      return { openWorkspace, loadFrame };
    }
  }
  return undefined;
};

let pending: Promise<NativeBinding> | undefined;

const loadBinding = (): Promise<NativeBinding> => {
  pending ??= import(nativeSpecifier)
    .then((module) => {
      const binding = findBinding(module);
      if (binding === undefined) {
        throw new Error("@lisca/native does not export openWorkspace and loadFrame.");
      }
      return binding;
    })
    .catch((cause: unknown) => {
      // Do not keep a failed load: the addon may be built while the host runs.
      pending = undefined;
      throw new NativeUnavailable({
        reason: `@lisca/native is unavailable: ${readableReason(cause)}`,
      });
    });
  return pending;
};

const optional = Schema.optional(Schema.NullishOr(Schema.String));

const RawSourceSchema = Schema.Struct({
  kind: Schema.String,
  path: Schema.String,
  subfolderTemplate: optional,
  filenameTemplate: optional,
});

const RawSampleSchema = Schema.Struct({
  name: Schema.String,
  positions: Schema.String,
  segmentationChannel: Schema.optional(Schema.NullishOr(Schema.Int)),
  signalChannels: Schema.Array(Schema.Int),
});

const RawAssaySchema = Schema.Struct({
  name: optional,
  assayType: Schema.String,
  intervalSeconds: Schema.optional(Schema.NullishOr(Schema.Number)),
  samples: Schema.Array(RawSampleSchema),
  defaultSegmentationChannel: Schema.optional(Schema.NullishOr(Schema.Int)),
  defaultSignalChannels: Schema.Array(Schema.Int),
  source: Schema.optional(Schema.NullishOr(RawSourceSchema)),
});

const RawWorkspaceSchema = Schema.Struct({
  version: Schema.Int,
  path: Schema.String,
  stage: Schema.String,
  assay: Schema.optional(Schema.NullishOr(RawAssaySchema)),
  assayError: optional,
  bboxPositions: Schema.Array(Schema.Int),
  roiPositions: Schema.Array(Schema.Int),
  roiCount: Schema.Int,
  hasAnnotations: Schema.Boolean,
  hasAnalysis: Schema.Boolean,
});

const toReport = (raw: Schema.Schema.Type<typeof RawWorkspaceSchema>): WorkspaceReport => ({
  workspacePath: raw.path,
  stage: raw.stage,
  assayType: raw.assay?.assayType ?? null,
  assayName: raw.assay?.name ?? null,
  assayError: raw.assayError ?? null,
  intervalSeconds: raw.assay?.intervalSeconds ?? null,
  samples: (raw.assay?.samples ?? []).map((sample) => ({
    name: sample.name,
    positions: sample.positions,
    segmentationChannel: sample.segmentationChannel ?? null,
    signalChannels: [...sample.signalChannels],
  })),
  sourceKind: raw.assay?.source?.kind ?? null,
  sourcePath: raw.assay?.source?.path ?? null,
  alignedPositions: [...raw.bboxPositions],
  roiPositions: [...raw.roiPositions],
  roiCount: raw.roiCount,
  hasAnnotations: raw.hasAnnotations,
  hasAnalysis: raw.hasAnalysis,
});

const decodeReport = (
  workspacePath: string,
  raw: unknown,
): Effect.Effect<WorkspaceReport, WorkspaceUnreadable> =>
  Schema.decodeUnknownEffect(RawWorkspaceSchema)(raw).pipe(
    Effect.map(toReport),
    Effect.mapError(
      () =>
        new WorkspaceUnreadable({
          workspacePath,
          reason: "The native core returned an unexpected workspace summary.",
        }),
    ),
    Effect.map((report) => {
      // The schema guarantees the shape; the path is the user's request.
      return { ...report, workspacePath };
    }),
  );

const toSourceDescriptor = (source: NativeSource): Record<string, unknown> => {
  const descriptor: Record<string, unknown> = {
    kind: source.kind,
    path: source.path,
  };
  if (source.subfolderTemplate !== undefined) {
    descriptor["subfolderTemplate"] = source.subfolderTemplate;
  }
  if (source.filenameTemplate !== undefined) {
    descriptor["filenameTemplate"] = source.filenameTemplate;
  }
  return descriptor;
};

const decodeFrame = (
  source: NativeSource,
  raw: unknown,
): Effect.Effect<LoadedFrame, FrameUnreadable> =>
  Effect.try({
    try: () => {
      if (typeof raw !== "object" || raw === null) {
        throw new Error("no frame data");
      }
      const frame = raw as {
        readonly width?: unknown;
        readonly height?: unknown;
        readonly pixels?: unknown;
        readonly contrast?: { readonly min?: unknown; readonly max?: unknown };
      };
      const { width, height, pixels } = frame;
      if (
        typeof width !== "number" ||
        typeof height !== "number" ||
        !(pixels instanceof Uint16Array)
      ) {
        throw new Error("frame pixels are not u16 samples");
      }
      if (pixels.length !== width * height) {
        throw new Error("frame pixel count does not match its size");
      }
      const min = frame.contrast?.min;
      const max = frame.contrast?.max;
      if (typeof min !== "number" || typeof max !== "number") {
        throw new Error("frame contrast is not a numeric range");
      }
      return {
        width,
        height,
        contrastMin: min,
        contrastMax: max,
        pixels,
      } satisfies LoadedFrame;
    },
    catch: () =>
      new FrameUnreadable({
        sourcePath: source.path,
        reason: "The native core returned an unexpected frame.",
      }),
  });

/**
 * Reads workspaces and frames through the real `@lisca/native` addon.
 *
 * The module loads on first use, so a host without the addon still starts and
 * answers every request with a typed `NativeUnavailable` failure.
 */
export const layerNative: Layer.Layer<WorkspaceReader> = Layer.succeed(
  WorkspaceReader,
  WorkspaceReader.of({
    read: (workspacePath) =>
      Effect.gen(function* () {
        const binding = yield* Effect.tryPromise({
          try: loadBinding,
          catch: (cause) =>
            cause instanceof NativeUnavailable
              ? cause
              : new NativeUnavailable({ reason: readableReason(cause) }),
        });
        const raw = yield* Effect.tryPromise({
          try: () => Promise.resolve(binding.openWorkspace(workspacePath)),
          catch: (cause) =>
            new WorkspaceUnreadable({
              workspacePath,
              reason: readableReason(cause),
            }),
        });
        return yield* decodeReport(workspacePath, raw);
      }),
    loadFrame: (source, frame: FrameIndex) =>
      Effect.gen(function* () {
        const binding = yield* Effect.tryPromise({
          try: loadBinding,
          catch: (cause) =>
            cause instanceof NativeUnavailable
              ? cause
              : new NativeUnavailable({ reason: readableReason(cause) }),
        });
        const raw = yield* Effect.tryPromise({
          try: () => Promise.resolve(binding.loadFrame(toSourceDescriptor(source), frame)),
          catch: (cause) =>
            new FrameUnreadable({
              sourcePath: source.path,
              reason: readableReason(cause),
            }),
        });
        return yield* decodeFrame(source, raw);
      }),
  }),
);

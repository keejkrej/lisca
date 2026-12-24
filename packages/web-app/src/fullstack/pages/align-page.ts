import { Command, Component, Router, Subscription, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  adjustAlignDriftTranslation,
  alignCropRequestId,
  applyDetectedAlignGrid,
  applyVariationExcludeWithEdge,
  buildBboxCsv,
  clearAlignDriftKeyframe,
  clearAlignDriftPins,
  countVisibleAlignGridPatterns,
  createDefaultAlignGrid,
  computeVariationExcludePreview,
  detectGridReport,
  effectiveAlignGrid,
  enumerateVisibleAlignGridPatterns,
  formatAxisValueLabel,
  formatSelectedAxisValueLabel,
  initialVariationExcludeThreshold,
  isAlignDriftTranslationEditable,
  normalizeAlignDrift,
  normalizeAlignGridState,
  rebaseAlignDriftReference,
  setAlignDriftDelta,
  upsertAlignDriftKeyframe,
  contrastForFrameChange,
  computeAutoContrast,
  type FrameResult,
} from "@lisca/utils";
import { ASSAY_TYPE } from "@lisca/client/app/assay-document";
import { catalogFromScan, resolveStoredFileIds } from "@lisca/client/app/position-index";
import { isValidStoredPositions, storedPositionRanges } from "@lisca/client/app/sample-positions";
import type { VariationExcludePreviewResponse } from "@lisca/contracts";
import {
  CanvasToastStack,
  cropConfirmCopy,
  type SliderNavigationControlProps,
} from "@lisca/instrument";
import { Button } from "@lisca/ui/button";
import { ModalScrim, PanelSection, RailControlStack, RailSectionStack } from "@lisca/ui/patterns";
import { StageCanvas, ViewportCard } from "@lisca/ui/shell";
import { Effect, Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import {
  activeCropId,
  CancelAlignCrop,
  cropProgressMessage,
  DetectAlignGrid,
  InspectAlignCrop,
  SaveAlignBbox,
  StartAlignCrop,
} from "../align-commands";
import { AlignCropTarget, AlignMessage } from "../align-messages";
import { ReadAlignState, ReadCropLatest, ReadSavedBboxPositions } from "../align-queries";
import { FullstackApi } from "../api";
import {
  AlignCanvas,
  AlignDriftRail,
  AlignGridRail,
  AlignSelectionRail,
  AlignToolSection,
  ContrastControl,
  VariationExcludeDialog,
  FrameNavigation,
} from "../instrument";
import { ReadAssayDocument, ReadSourceInspection } from "../queries";
import { IdleAlignRailHostView } from "../components/idle-stage-shell";
import {
  StageMessage,
  missingData,
  isMissingData,
  noAssay,
  type StageMessageOptions,
} from "../components/stage-message";
import { ProductExpertMode, ProductShell } from "../components/product-shell";
import { FullstackRoute } from "../routes";
import { stageShortcuts } from "../stage-shortcuts";
import { guardUnsavedEdits } from "../unsaved-edits";
import {
  AlignDriftSchema,
  AlignGridStateSchema,
  AlignPatternCoordSchema,
  CropProgressSchema,
  type AssayDocument,
  type CropProgress,
  type DetectGridResult,
  type AlignDrift,
  type AlignGridState,
  type AlignPatternCoord,
  type LoadedFrame,
  type SavedAlignState,
  type SourceDescriptor,
  type SourceInspection,
} from "../types";

const ContrastWindowSchema = Schema.Struct({ min: Schema.Number, max: Schema.Number });

const AlignModelSchema = Schema.Struct({
  pos: Schema.Number,
  channel: Schema.Number,
  time: Schema.Number,
  z: Schema.Number,
  templateGrid: AlignGridStateSchema,
  contrastLocked: Schema.Boolean,
  contrast: Schema.NullOr(ContrastWindowSchema),
});

const AlignmentSnapshotSchema = Schema.Struct({
  grid: AlignGridStateSchema,
  drift: Schema.NullOr(AlignDriftSchema),
  excludedPatterns: Schema.Array(AlignPatternCoordSchema),
});

const PendingAlignmentAction = Schema.Union([
  Schema.Struct({ kind: Schema.Literal("page"), route: FullstackRoute }),
  Schema.Struct({ kind: Schema.Literal("position"), pos: Schema.Number }),
  Schema.Struct({ kind: Schema.Literal("crop") }),
]);

const AlignNavigationEvents = UiSchema.TaggedEnum({
  PositionChanged: { pos: Schema.Number, templateGrid: AlignGridStateSchema },
  ChannelChanged: { channel: Schema.Number },
  TimeChanged: { time: Schema.Number },
  ZChanged: { z: Schema.Number },
  ContrastPersisted: {
    contrast: Schema.NullOr(ContrastWindowSchema),
    locked: Schema.Boolean,
  },
});

const StageModelSchema = Schema.Struct({
  frame: Schema.NullOr(Schema.Unknown),
  frameError: Schema.NullOr(Schema.String),
  ...AlignmentSnapshotSchema.fields,
  baseline: AlignmentSnapshotSchema,
  submitted: Schema.NullOr(AlignmentSnapshotSchema),
  pending: Schema.NullOr(PendingAlignmentAction),
  leaveApproved: Schema.Boolean,
  variationPreview: Schema.NullOr(Schema.Unknown),
  variationThreshold: Schema.Number,
  variationLoading: Schema.Boolean,
  detectReport: Schema.String,
  detectLowConfidence: Schema.Boolean,
  detecting: Schema.Boolean,
  saving: Schema.Boolean,
  saveError: Schema.NullOr(Schema.String),
  saved: Schema.Boolean,
  status: Schema.String,
  toolMode: Schema.String,
  spacingZoomLocked: Schema.Boolean,
  patternZoomLocked: Schema.Boolean,
  manualExclusionEnabled: Schema.Boolean,
  contrastLocked: Schema.Boolean,
  contrast: Schema.NullOr(Schema.Struct({ min: Schema.Number, max: Schema.Number })),
  cropInspecting: Schema.Boolean,
  cropInspectionKey: Schema.NullOr(Schema.String),
  cropUnaligned: Schema.NullOr(Schema.Array(Schema.Int)),
  cropConfirm: Schema.NullOr(Schema.Array(AlignCropTarget)),
  cropProgress: Schema.NullOr(CropProgressSchema),
  startingCropId: Schema.NullOr(Schema.String),
  cropRequestId: Schema.NullOr(Schema.String),
  cropError: Schema.NullOr(Schema.String),
});

type StageModel = typeof StageModelSchema.Type;
type AlignmentSnapshot = typeof AlignmentSnapshotSchema.Type;
type PendingAlignment = typeof PendingAlignmentAction.Type;
type AlignNavigationEvent = typeof AlignNavigationEvents.Type;

const alignmentSnapshot = ({ grid, drift, excludedPatterns }: AlignmentSnapshot) => ({
  grid,
  drift,
  excludedPatterns,
});

const alignmentKey = ({ grid, drift, excludedPatterns }: AlignmentSnapshot) =>
  JSON.stringify({
    grid: normalizeAlignGridState(grid),
    patterns: excludedPatterns
      .map(({ i, j }) => [i, j])
      .sort((a, b) => a[0]! - b[0]! || a[1]! - b[1]!),
    drift: drift === null ? null : normalizeAlignDrift(drift),
  });

const alignmentDirty = (model: StageModel) => alignmentKey(model) !== alignmentKey(model.baseline);

const cropInspectionKey = (input: { readonly source: unknown; readonly scan: unknown }) => {
  const { kind, path, subfolderTemplate, filenameTemplate } = input.source as SourceDescriptor;
  return JSON.stringify([
    kind,
    path,
    subfolderTemplate,
    filenameTemplate,
    (input.scan as SourceInspection).positions,
  ]);
};

const continueAlignment = <R>(
  step: Component.Step<StageModel, AlignMessage, AlignNavigationEvent, R>,
  action: PendingAlignment,
  input: {
    readonly workspacePath: string;
    readonly source: unknown;
    readonly scan: unknown;
    readonly cropScopeError: string | null;
  },
  templateGrid: AlignGridState,
) => {
  switch (action.kind) {
    case "page":
      return step
        .evolve({ leaveApproved: true })
        .run(
          Router.push(FullstackRoute, action.route).pipe(
            Command.map(() => AlignMessage.LeaveFinished()),
          ),
        );
    case "position":
      return step.emit(AlignNavigationEvents.PositionChanged({ pos: action.pos, templateGrid }));
    case "crop": {
      if (input.cropScopeError !== null) return step.evolve({ cropError: input.cropScopeError });
      const [first, ...rest] = (input.scan as SourceInspection).positions;
      if (first === undefined) return step;
      return step
        .evolve({
          cropInspecting: true,
          cropInspectionKey: cropInspectionKey(input),
          cropError: null,
          status: "Checking saved alignments…",
        })
        .run(
          InspectAlignCrop.make({
            workspacePath: input.workspacePath,
            positions: [first, ...rest],
          }),
        );
    }
  }
};

const sourceFromDocument = (
  document: AssayDocument,
): { readonly source: SourceDescriptor } | null => {
  const root = document.summary;
  if (root === null) return null;
  return {
    source:
      root.data.type === "folder"
        ? {
            kind: "folder",
            path: root.data.path,
            subfolderTemplate: root.data.template.subfolder,
            filenameTemplate: root.data.template.filename,
          }
        : { kind: root.data.type, path: root.data.path },
  };
};

const frameDisplay = (
  frame: LoadedFrame | null,
  contrast: { min: number; max: number } | null,
): FrameResult | null => {
  if (frame === null) return null;
  const domain = { min: frame.contrastMin, max: frame.contrastMax };
  return {
    width: frame.width,
    height: frame.height,
    pixels: frame.pixels,
    pixelType: "uint16",
    contrastDomain: domain,
    suggestedContrast: computeAutoContrast(frame.pixels, domain),
    appliedContrast: contrast ?? domain,
  };
};

const stageBusy = (model: StageModel) =>
  model.saving ||
  model.detecting ||
  model.cropInspecting ||
  model.startingCropId !== null ||
  model.cropRequestId !== null;

const axisNavigation = (
  values: readonly number[],
  selected: number,
  change: (value: number) => AlignMessage,
): SliderNavigationControlProps<AlignMessage> => {
  const index = Math.max(0, values.indexOf(selected));
  const max = Math.max(0, values.length - 1);
  const tagAt = (offset: number) =>
    values[Math.min(max, Math.max(0, Math.round(offset)))] ?? selected;
  return {
    value: index,
    min: 0,
    max,
    step: 1,
    axisValues: values,
    disabled: max === 0,
    previousDisabled: index === 0,
    nextDisabled: index === max,
    onCommit: (offset) => change(tagAt(offset)),
    onPrevious: change(tagAt(index - 1)),
    onNext: change(tagAt(index + 1)),
  };
};

export const AlignStageNoDeps = Html.component({
  name: "AlignStage",
  props: Schema.Struct({
    workspacePath: Schema.String,
    source: Schema.Unknown,
    scan: Schema.Unknown,
    pos: Schema.Number,
    channel: Schema.Number,
    time: Schema.Number,
    z: Schema.Number,
    defaultTime: Schema.Number,
    savedState: Schema.NullOr(Schema.Unknown),
    templateGrid: AlignGridStateSchema,
    savedInitially: Schema.Boolean,
    cropScopeError: Schema.NullOr(Schema.String),
    cropLatest: Schema.NullOr(CropProgressSchema),
    initialContrastLocked: Schema.optional(Schema.Boolean),
    initialContrast: Schema.optional(Schema.NullOr(ContrastWindowSchema)),
  }),
  model: StageModelSchema,
  message: AlignMessage,
  events: AlignNavigationEvents,
  reads: { expertMode: { owner: ProductExpertMode, optional: true } },
  restore: (model) => ({
    ...model,
    frame: null,
    detecting: false,
    saving: false,
    submitted: null,
    leaveApproved: false,
    cropInspecting: false,
    startingCropId: null,
  }),
}).make({
  init: ($) => {
    const saved = $.props.savedState as SavedAlignState | null;
    const baseline = {
      grid: saved?.grid ?? $.props.templateGrid,
      drift: saved?.drift ?? null,
      excludedPatterns: saved?.excludedPatterns ?? [],
    };
    return {
      frame: null,
      frameError: null,
      ...baseline,
      baseline,
      submitted: null,
      pending: null,
      leaveApproved: false,
      variationPreview: null,
      variationThreshold: 0,
      variationLoading: false,
      detectReport: "",
      detectLowConfidence: false,
      detecting: false,
      saving: false,
      saveError: null,
      saved: $.props.savedInitially,
      status: "Loading frame…",
      toolMode: "pan",
      spacingZoomLocked: true,
      patternZoomLocked: true,
      manualExclusionEnabled: false,
      contrastLocked: $.props.initialContrastLocked ?? false,
      contrast: $.props.initialContrast ?? null,
      cropInspecting: false,
      cropInspectionKey: null,
      cropUnaligned: null,
      cropConfirm: null,
      cropProgress: $.props.cropLatest,
      startingCropId: null,
      cropRequestId: activeCropId($.props.cropLatest),
      cropError: $.props.cropLatest?.error ?? null,
    };
  },
  update: {
    PageRequested: ($, { route }) => {
      if (route._tag === "Align" && route.search.workspace === $.props.workspacePath)
        return $.model;
      const action = { kind: "page", route } as const;
      return alignmentDirty($.model) || $.model.saving || $.model.detecting
        ? $.evolve({ pending: action })
        : continueAlignment($.evolve({}), action, $.props, $.model.grid);
    },
    LeaveFinished: ($) => $.evolve({ leaveApproved: false }),
    PendingCancelled: ($) => $.evolve({ pending: null }),
    SkipSaveRequested: ($) => {
      if ($.model.pending === null || $.model.saving || $.model.detecting) return $.model;
      const step = $.evolve({
        ...$.model.baseline,
        pending: null,
        variationPreview: null,
        manualExclusionEnabled: false,
        detectReport: "",
        detectLowConfidence: false,
      });
      return continueAlignment(step, $.model.pending, $.props, $.model.baseline.grid);
    },
    FrameLoaded: ($, { frame }) => $.evolve({ frame, frameError: null, status: "Frame loaded." }),
    FrameFailed: ($, { reason }) => $.evolve({ frame: null, frameError: reason, status: reason }),
    ContrastChanged: ($, { contrast }) => {
      const locked = contrast !== null;
      return $.evolve({
        contrast,
        contrastLocked: locked,
        status: "Display contrast changed.",
      }).emit(AlignNavigationEvents.ContrastPersisted({ contrast, locked }));
    },
    ContrastLocked: ($, { locked }) => {
      const nextContrast = contrastForFrameChange(
        $.model.contrast,
        locked,
        frameDisplay($.model.frame as LoadedFrame | null, $.model.contrast),
      );
      return $.evolve({
        contrastLocked: locked,
        // Lock pins the on-screen window; unlock returns to each frame's raw domain.
        contrast: nextContrast,
        status: locked
          ? "Display contrast locked across frames."
          : "Display contrast follows each frame.",
      }).emit(AlignNavigationEvents.ContrastPersisted({ contrast: nextContrast, locked }));
    },
    GridChanged: ($, { grid }) =>
      $.evolve({ grid: normalizeAlignGridState(grid as AlignGridState) }),
    DetectRequested: ($, { shape }) =>
      $.evolve({ detecting: true, status: "Detecting lattice…" }).run(
        DetectAlignGrid.make({
          source: $.props.source,
          frame: { pos: $.props.pos, channel: $.props.channel, time: $.props.time, z: $.props.z },
          shape,
        }),
      ),
    Detected: ($, { result }) => {
      const detected = result as DetectGridResult;
      const grid = applyDetectedAlignGrid(
        $.model.grid as AlignGridState,
        $.model.drift as AlignDrift | null,
        $.props.time,
        {
          enabled: detected.enabled,
          shape: detected.shape as "rect" | "square" | "hex",
          tx: detected.tx,
          ty: detected.ty,
          rotation: detected.rotation,
          spacingA: detected.spacingA,
          spacingB: detected.spacingB,
          patternWidth: detected.patternWidth,
          patternHeight: detected.patternHeight,
          opacity: detected.opacity,
        },
      );
      const report = detectGridReport(detected);
      return $.evolve({
        detecting: false,
        grid,
        detectReport: report.text,
        detectLowConfidence: report.lowConfidence,
        status: report.text,
      });
    },
    DetectFailed: ($, { reason }) =>
      $.evolve({ detecting: false, detectLowConfidence: false, status: reason }),
    ExcludedPatternsChanged: ($, { patterns }) => {
      const next = patterns as ReadonlyArray<AlignPatternCoord>;
      const first = next[0];
      return $.evolve({
        excludedPatterns: [...next],
        status: first ? "Excluded patterns changed." : "Exclusions cleared.",
      });
    },
    DriftChanged: ($, { drift }) => $.evolve({ drift: drift as AlignDrift | null }),
    GridDriftChanged: ($, { grid, drift }) =>
      $.evolve({
        grid: normalizeAlignGridState(grid as AlignGridState),
        drift: drift as AlignDrift | null,
      }),
    SetKeyframe: ($) =>
      $.evolve({
        drift: upsertAlignDriftKeyframe(
          $.model.drift as AlignDrift | null,
          $.props.time,
          $.props.time,
        ),
      }),
    SetReference: ($) => {
      const rebased = rebaseAlignDriftReference(
        $.model.grid as AlignGridState,
        $.model.drift as AlignDrift | null,
        $.props.time,
      );
      return $.evolve({ grid: rebased.grid, drift: rebased.drift });
    },
    ClearKeyframe: ($) =>
      $.evolve({
        drift: clearAlignDriftKeyframe($.model.drift as AlignDrift | null, $.props.time),
      }),
    ClearDrift: ($) => $.evolve({ drift: clearAlignDriftPins($.model.drift as AlignDrift | null) }),
    ToolChanged: ($, { mode }) => $.evolve({ toolMode: mode, manualExclusionEnabled: false }),
    SpacingZoomLocked: ($, { locked }) => $.evolve({ spacingZoomLocked: locked }),
    PatternZoomLocked: ($, { locked }) => $.evolve({ patternZoomLocked: locked }),
    ManualExclusionChanged: ($, { enabled }) => $.evolve({ manualExclusionEnabled: enabled }),
    SaveRequested: ($) => {
      if ($.model.saving || $.model.detecting) return $.model;
      const frame = $.model.frame as LoadedFrame | null;
      const submitted = alignmentSnapshot($.model);
      if (frame === null) return $.model;
      const poseTime = submitted.drift?.referenceTime ?? $.props.time;
      const effective = effectiveAlignGrid(submitted.grid, submitted.drift, poseTime);
      if (
        countVisibleAlignGridPatterns(frame, effective, submitted.excludedPatterns).included === 0
      ) {
        const status = "No visible ROIs to save. Check the grid spacing and selection.";
        return $.evolve({ saveError: status, status });
      }
      const display = frameDisplay(frame, null);
      const csv =
        display === null ? "" : buildBboxCsv(display, effective, submitted.excludedPatterns);
      return $.evolve({
        saving: true,
        submitted,
        saveError: null,
        status: "Saving bbox and alignment…",
      }).run(
        SaveAlignBbox.make({
          workspacePath: $.props.workspacePath,
          pos: $.props.pos,
          csv,
          ...submitted,
          overwrite: true,
        }),
      );
    },
    SavedBbox: ($, { result }) => {
      const submitted = $.model.submitted;
      if (submitted === null) return $.model;
      const changedSinceSubmit = alignmentKey($.model) !== alignmentKey(submitted);
      const step = $.evolve({
        saving: false,
        saved: true,
        baseline: submitted,
        submitted: null,
        pending: changedSinceSubmit ? $.model.pending : null,
        status: changedSinceSubmit
          ? "Saved the submitted alignment. Current edits remain unsaved."
          : `Saved bbox and alignment to ${result.bboxPath}.`,
      });
      return $.model.pending === null || changedSinceSubmit
        ? step
        : continueAlignment(step, $.model.pending, $.props, submitted.grid);
    },
    SaveFailed: ($, { reason }) =>
      $.evolve({ saving: false, submitted: null, saveError: reason, status: reason }),
    CropInspectRequested: ($) => {
      if (stageBusy($.model) || $.model.cropConfirm !== null || $.model.cropUnaligned !== null)
        return $.model;
      const action = { kind: "crop" } as const;
      return alignmentDirty($.model)
        ? $.evolve({ pending: action })
        : continueAlignment($.evolve({}), action, $.props, $.model.grid);
    },
    CropInspected: ($, { positions }) =>
      $.evolve({
        cropInspecting: false,
        cropConfirm: positions,
        status: "Crop positions inspected.",
      }),
    CropUnaligned: ($, { positions }) =>
      $.evolve({
        cropInspecting: false,
        cropUnaligned: positions,
        status: "Not all positions aligned.",
      }),
    CropGoToUnaligned: ($) => {
      if ($.model.cropInspectionKey !== cropInspectionKey($.props)) {
        return $.evolve({ cropUnaligned: null });
      }
      const positions = $.model.cropUnaligned ?? [];
      const scan = $.props.scan as SourceInspection;
      const currentIndex = scan.positions.indexOf($.props.pos);
      const next =
        positions.find((pos) => scan.positions.indexOf(pos) > currentIndex) ?? positions[0];
      const step = $.evolve({ cropUnaligned: null });
      return next === undefined || next === $.props.pos
        ? step
        : step.emit(
            AlignNavigationEvents.PositionChanged({ pos: next, templateGrid: $.model.grid }),
          );
    },
    CropInspectFailed: ($, { reason }) =>
      $.evolve({ cropInspecting: false, cropError: reason, status: reason }),
    CropStartRequested: ($, { decision }) => {
      if (stageBusy($.model) || $.model.cropConfirm === null) return $.model;
      if (
        $.props.cropScopeError !== null ||
        $.model.cropInspectionKey !== cropInspectionKey($.props)
      ) {
        return $.evolve({
          cropConfirm: null,
          cropError:
            $.props.cropScopeError ?? "The source or selected positions changed. Check crop again.",
        });
      }
      if (alignmentDirty($.model)) {
        return $.evolve({ cropConfirm: null, pending: { kind: "crop" } });
      }
      const eligible = $.model.cropConfirm;
      const existing = eligible.filter((position) => position.roiExists);
      if (decision === "start" ? existing.length > 0 : existing.length === 0) return $.model;
      const positions = eligible
        .filter((position) => decision !== "skip" || !position.roiExists)
        .map((position) => position.pos);
      if (positions.length === 0) {
        return $.evolve({
          cropConfirm: null,
          status:
            existing.length > 0
              ? `Kept existing crops for ${existing.map(({ pos }) => `Pos${pos}`).join(", ")}.`
              : "No positions have crop boxes.",
        });
      }
      // Include the workspace identity and a fresh attempt nonce: switching
      // workspaces must not reuse a Position's request id from another run.
      const requestId = alignCropRequestId($.props.workspacePath, $.props.pos);
      return $.evolve({
        cropConfirm: null,
        cropError: null,
        cropProgress: null,
        startingCropId: requestId,
        status: "Starting crop…",
      }).run(
        StartAlignCrop.make({
          workspacePath: $.props.workspacePath,
          source: $.props.source,
          positions,
          requestId,
          overwrite: decision === "overwrite",
        }),
      );
    },
    // The host may attach our submission to another running request.
    CropStarted: ($, { submittedId, requestId }) =>
      $.model.startingCropId !== submittedId
        ? $.model
        : $.evolve({ startingCropId: null, cropRequestId: requestId, status: "Crop queued." }),
    CropStartFailed: ($, { submittedId, reason }) =>
      $.model.startingCropId !== submittedId
        ? $.model
        : $.evolve({ startingCropId: null, cropError: reason, status: reason }),
    CropProgressed: ($, { progress }) => {
      if (progress.requestId !== $.model.cropRequestId) return $.model;
      return $.evolve({
        cropProgress: progress,
        cropRequestId: activeCropId(progress),
        cropError: progress.error ?? null,
        status: progress.error ?? progress.message ?? `Crop ${progress.status}.`,
      });
    },
    CropProgressFailed: ($, { requestId, reason }) =>
      $.model.cropRequestId !== requestId
        ? $.model
        : $.evolve({ cropError: reason, status: reason }),
    CropCancelRequested: ($) =>
      $.model.cropRequestId === null
        ? $.evolve({ cropConfirm: null, cropUnaligned: null, status: "Crop cancelled." })
        : $.run(
            CancelAlignCrop.make({
              workspacePath: $.props.workspacePath,
              requestId: $.model.cropRequestId,
            }),
          ),
    CropMissing: ($, { requestId }) => {
      if ($.model.cropRequestId !== requestId) return $.model;
      const reason =
        "Crop progress is no longer available. Check the workspace before cropping again.";
      return $.evolve({
        cropRequestId: null,
        cropProgress: null,
        cropError: reason,
        status: reason,
      });
    },
    RequestVariationExclude: ($) => {
      const frame = $.model.frame as LoadedFrame | null;
      if (frame === null) return $.evolve({ status: "Load a frame before log-std exclusion." });
      const display = frameDisplay(frame, null);
      if (display === null) return $.model;
      const grid = effectiveAlignGrid(
        $.model.grid as AlignGridState,
        $.model.drift as AlignDrift | null,
        $.props.time,
      );
      const patterns = enumerateVisibleAlignGridPatterns(display, grid);
      if (patterns.length === 0) {
        return $.evolve({ status: "No visible patterns for log-std exclude." });
      }
      const preview = computeVariationExcludePreview(display, patterns);
      return $.evolve({
        variationPreview: preview,
        variationThreshold: initialVariationExcludeThreshold(
          $.model.variationThreshold,
          preview.scoreMax,
        ),
        status: "Log-std preview ready.",
      });
    },
    VariationPreviewReady: ($, { preview, threshold }) =>
      $.evolve({
        variationPreview: preview,
        variationThreshold: threshold,
        variationLoading: false,
      }),
    VariationPreviewFailed: ($, { reason }) =>
      $.evolve({ variationLoading: false, status: reason }),
    SetVariationThreshold: ($, { threshold }) =>
      $.evolve({ variationThreshold: threshold, variationPreview: $.model.variationPreview }),
    ApplyVariationExclude: ($) => {
      const preview = $.model.variationPreview as { readonly eligiblePatternCount?: number } | null;
      const frame = $.model.frame as LoadedFrame | null;
      if (preview === null || frame === null) return $.model;
      const display = frameDisplay(frame, null);
      if (display === null) return $.model;
      const grid = effectiveAlignGrid(
        $.model.grid as AlignGridState,
        $.model.drift as AlignDrift | null,
        $.props.time,
      );
      const applied = applyVariationExcludeWithEdge(
        $.model.excludedPatterns as AlignPatternCoord[],
        display,
        grid,
        { preview: preview as never, threshold: $.model.variationThreshold },
      );
      return $.evolve({
        excludedPatterns: applied.patterns,
        variationPreview: null,
        status: `Log-std excluded ${applied.variationPatterns.length} of ${applied.eligiblePatternCount} patterns.`,
      });
    },
    CancelVariationExclude: ($) =>
      $.evolve({ variationPreview: null, status: "Log-std exclude cancelled." }),
    Notice: ($, { text }) => $.evolve({ status: text }),
    PositionChanged: ($, { pos }) => {
      if (pos === $.props.pos) return $.model;
      const action = { kind: "position", pos } as const;
      return alignmentDirty($.model) || $.model.saving || $.model.detecting
        ? $.evolve({ pending: action })
        : continueAlignment($.evolve({}), action, $.props, $.model.grid);
    },
    ChannelChanged: ($, { channel }) =>
      channel === $.props.channel
        ? $.model
        : $.evolve({ frame: null, frameError: null, status: "Loading frame…" }).emit(
            AlignNavigationEvents.ChannelChanged({ channel }),
          ),
    TimeChanged: ($, { time }) =>
      time === $.props.time
        ? $.model
        : $.evolve({ frame: null, frameError: null, status: "Loading frame…" }).emit(
            AlignNavigationEvents.TimeChanged({ time }),
          ),
    ZChanged: ($, { z }) =>
      z === $.props.z
        ? $.model
        : $.evolve({ frame: null, frameError: null, status: "Loading frame…" }).emit(
            AlignNavigationEvents.ZChanged({ z }),
          ),
  },
  subscriptions: ($) => {
    const source = $.props.source as SourceDescriptor;
    const frameSubscription = Subscription.make(
      "align-frame",
      [
        source.kind,
        source.path,
        source.subfolderTemplate ?? "",
        source.filenameTemplate ?? "",
        $.props.pos,
        $.props.channel,
        $.props.time,
        $.props.z,
      ] as const,
      ([kind, path, subfolderTemplate, filenameTemplate, pos, channel, time, z]) =>
        Stream.unwrap(
          Effect.gen(function* () {
            const api = yield* FullstackApi;
            return Stream.fromEffect(
              api.loadFrame(
                {
                  kind,
                  path,
                  ...(subfolderTemplate === "" ? {} : { subfolderTemplate }),
                  ...(filenameTemplate === "" ? {} : { filenameTemplate }),
                },
                { pos, channel, time, z },
              ),
            ).pipe(
              Stream.map((frame) => AlignMessage.FrameLoaded({ frame })),
              Stream.catch((error) =>
                Stream.make(AlignMessage.FrameFailed({ reason: error.reason })),
              ),
            );
          }),
        ),
    );
    const cropSubscription =
      $.model.cropRequestId === null
        ? []
        : [
            Subscription.make(
              "align-crop-progress",
              [$.props.workspacePath, $.model.cropRequestId] as const,
              ([workspacePath, requestId]) =>
                Stream.unwrap(
                  Effect.gen(function* () {
                    const api = yield* FullstackApi;
                    return Stream.tick("400 millis").pipe(
                      // Give hydration time to adopt the server's initial progress.
                      Stream.drop(1),
                      Stream.mapEffect(() =>
                        api.cropProgress(requestId).pipe(
                          Effect.flatMap((progress) =>
                            cropProgressMessage(workspacePath, requestId, progress),
                          ),
                          Effect.catch((error) =>
                            Effect.succeed(
                              AlignMessage.CropProgressFailed({
                                requestId,
                                reason: `Retrying crop progress. ${error.reason}`,
                              }),
                            ),
                          ),
                        ),
                      ),
                    );
                  }),
                ),
            ),
          ];
    const scan = $.props.scan as SourceInspection;
    const pos = scan.positions.indexOf($.props.pos);
    const positionStep = (idx: number) =>
      scan.positions[idx] === undefined
        ? undefined
        : AlignMessage.PositionChanged({ pos: scan.positions[idx] });
    const enabled =
      !stageBusy($.model) && !$.model.pending && !$.model.variationPreview && !$.model.cropConfirm;
    return [
      stageShortcuts<AlignMessage>(
        {
          s: $.model.frame ? AlignMessage.SaveRequested() : undefined,
          c:
            $.model.frame && $.props.cropScopeError === null
              ? AlignMessage.CropInspectRequested()
              : undefined,
          ArrowLeft: positionStep(pos - 1),
          ArrowRight: positionStep(pos + 1),
        },
        enabled,
      ),
      frameSubscription,
      ...cropSubscription,
      ...(!$.model.leaveApproved && alignmentDirty($.model) ? guardUnsavedEdits("align") : []),
    ];
  },
  view: (h, model) => {
    const frame = model.frame as LoadedFrame | null;
    const grid = model.grid as AlignGridState;
    const drift = model.drift as AlignDrift | null;
    const effective = effectiveAlignGrid(grid, drift, h.props.time);
    const frameDisplayValue = frameDisplay(frame, model.contrast);
    const counts = frame
      ? countVisibleAlignGridPatterns(
          frame,
          effective,
          model.excludedPatterns as AlignPatternCoord[],
        )
      : { included: 0, excluded: 0 };
    const cropProgress = model.cropProgress as CropProgress | null;
    const busy = stageBusy(model);
    const cropRunning = model.cropRequestId !== null;
    const cropPlan = model.cropConfirm;
    const cropTargets = cropPlan ?? [];
    const conflicts = cropTargets.filter((position) => position.roiExists);
    const cropCollision =
      conflicts.length === 0
        ? undefined
        : cropConfirmCopy({ existingCount: conflicts.length, totalCount: cropTargets.length });
    const scan = h.props.scan as SourceInspection;
    const expert = h.reads.expertMode?.enabled ?? false;
    const saved = model.saved || h.props.savedInitially;
    const dirty = alignmentDirty(model);
    const posIndex = Math.max(0, scan.positions.indexOf(h.props.pos));
    const channelIndex = Math.max(0, scan.channels.indexOf(h.props.channel));
    const previousPosition = AlignMessage.PositionChanged({
      pos: scan.positions[posIndex - 1] ?? h.props.pos,
    });
    const nextPosition = AlignMessage.PositionChanged({
      pos: scan.positions[posIndex + 1] ?? h.props.pos,
    });
    const firstPosition = busy || posIndex === 0;
    const lastPosition = busy || posIndex === scan.positions.length - 1;
    const positionLabel =
      formatSelectedAxisValueLabel(scan.positions, h.props.pos, scan.labels) ?? String(h.props.pos);
    const gridRailProps = {
      grid,
      shownTranslation: { tx: effective.tx, ty: effective.ty },
      translationEditable: isAlignDriftTranslationEditable(drift, h.props.time),
      disabled: busy || frame === null,
      detecting: model.detecting,
      detectReport: model.detectReport,
      detectLowConfidence: model.detectLowConfidence,
      sectionAppearance: "rail" as const,
      onGridChange: (next: AlignGridState) => AlignMessage.GridChanged({ grid: next }),
      onTranslationDelta: (dx: number, dy: number) => {
        const adjusted = adjustAlignDriftTranslation(grid, drift, h.props.time, dx, dy);
        return AlignMessage.GridDriftChanged({ grid: adjusted.grid, drift: adjusted.drift });
      },
    };

    return ProductShell(h, {
      active: "align",
      workspacePath: h.props.workspacePath,
      showExpert: true,
      onNavigate: (route) => AlignMessage.PageRequested({ route }),
      main: [
        ViewportCard(h, {
          children: StageCanvas(h, {
            captionLeft: `Position ${positionLabel} · ${dirty ? "Unsaved changes" : saved ? "Saved" : "Not saved"}`,
            captionRight: frame === null ? "No frame" : `${frame.width} × ${frame.height} px`,
            notice:
              frame === null || model.status === "Frame loaded."
                ? undefined
                : CanvasToastStack(h, { messages: [{ text: model.status }] }),
            children:
              model.frameError !== null
                ? StageMessage(h, {
                    ...(isMissingData(model.frameError)
                      ? missingData
                      : {
                          title: "Could not load acquisition",
                          detail: model.frameError,
                          action: "Metadata" as const,
                        }),
                    workspacePath: h.props.workspacePath,
                  })
                : AlignCanvas(h, {
                    class: "h-full w-full",
                    emptyText: "Loading frame…",
                    frame: frameDisplayValue,
                    grid: effective,
                    excludedPatterns: model.excludedPatterns as AlignPatternCoord[],
                    toolMode: model.manualExclusionEnabled ? "pan" : (model.toolMode as never),
                    cursor: model.manualExclusionEnabled ? "crosshair" : undefined,
                    editor: {
                      disabled:
                        busy ||
                        frame === null ||
                        (!model.manualExclusionEnabled &&
                          model.toolMode === "pan" &&
                          !isAlignDriftTranslationEditable(drift, h.props.time)),
                      manualExclusionEnabled: model.manualExclusionEnabled,
                      spacingZoomLocked: model.spacingZoomLocked,
                      patternZoomLocked: model.patternZoomLocked,
                    },
                    onGridCommit: (preview, intent, start) =>
                      intent === "offset"
                        ? gridRailProps.onTranslationDelta(
                            preview.tx - start.tx,
                            preview.ty - start.ty,
                          )
                        : AlignMessage.GridChanged({
                            grid: { ...preview, tx: grid.tx, ty: grid.ty },
                          }),
                    onExcludedPatternsChange: (patterns) =>
                      AlignMessage.ExcludedPatternsChanged({ patterns }),
                  }),
          }),
        }),
        h.span
          .class("sr-only")
          .attr("data-testid", "align-status")
          .attr("role", "status")
          .children(model.status),
        VariationExcludeDialog(h, {
          key: "align-variation-exclude",
          state:
            model.variationPreview === null
              ? null
              : {
                  preview: model.variationPreview as VariationExcludePreviewResponse,
                  threshold: model.variationThreshold,
                },
          onApply: AlignMessage.ApplyVariationExclude(),
          onCancel: AlignMessage.CancelVariationExclude(),
          onThresholdChange: (threshold) => AlignMessage.SetVariationThreshold({ threshold }),
        }),
        model.cropUnaligned === null
          ? undefined
          : ModalScrim(h, {
              key: "align-crop-unaligned",
              surfaceClass: "p-5",
              ariaLabelledby: "align-crop-unaligned-title",
              dismissible: false,
              children: h.div.class("space-y-4").children(
                h.div
                  .class("space-y-1")
                  .children(
                    h.h2
                      .attr("id", "align-crop-unaligned-title")
                      .class("font-medium text-foreground")
                      .children("Not all positions aligned"),
                    h.p
                      .class("text-sm text-muted-foreground")
                      .children(
                        `Save an alignment for ${model.cropUnaligned.map((pos) => `Pos${pos}`).join(", ")} before cropping.`,
                      ),
                  ),
                h.div.class("flex justify-end gap-2").children(
                  Button(h, {
                    type: "button",
                    variant: "outline",
                    onPress: AlignMessage.CropCancelRequested(),
                  }).children("Cancel"),
                  Button(h, {
                    type: "button",
                    onPress: AlignMessage.CropGoToUnaligned(),
                  }).children("Go to unaligned"),
                ),
              ),
            }),
        cropPlan === null
          ? undefined
          : ModalScrim(h, {
              key: "align-crop-confirm",
              surfaceClass: "p-5",
              ariaLabelledby: "align-crop-confirm-title",
              dismissible: false,
              children: h.div.class("space-y-4").children(
                h.div.class("space-y-1").children(
                  h.h2
                    .attr("id", "align-crop-confirm-title")
                    .class("font-medium text-foreground")
                    .children(cropCollision?.title ?? "All positions aligned"),
                  h.p
                    .class("text-sm text-muted-foreground")
                    .children(
                      cropCollision?.description ?? "Crop ROI images from the saved alignments?",
                    ),
                  h.p
                    .class("text-xs text-muted-foreground")
                    .children(
                      `Crop targets: ${cropTargets.map(({ pos }) => `Pos${pos}`).join(", ") || "none"}.`,
                    ),
                  conflicts.length === 0
                    ? undefined
                    : h.p
                        .class("text-xs text-muted-foreground")
                        .children(
                          `Existing output: ${conflicts.map(({ pos }) => `Pos${pos}`).join(", ")}.`,
                        ),
                ),
                h.div.class("flex flex-wrap justify-end gap-2").children(
                  Button(h, {
                    type: "button",
                    variant: "outline",
                    onPress: AlignMessage.CropCancelRequested(),
                  }).children("Cancel"),
                  cropCollision === undefined
                    ? undefined
                    : Button(h, {
                        type: "button",
                        variant: "outline",
                        onPress: AlignMessage.CropStartRequested({ decision: "skip" }),
                      }).children("Skip Existing"),
                  Button(h, {
                    type: "button",
                    disabled: cropTargets.length === 0,
                    variant: cropCollision === undefined ? "default" : "destructive",
                    onPress: AlignMessage.CropStartRequested({
                      decision: cropCollision === undefined ? "start" : "overwrite",
                    }),
                  }).children(cropCollision === undefined ? "Start crop" : "Overwrite"),
                ),
              ),
            }),
        model.pending === null
          ? undefined
          : ModalScrim(h, {
              key: "align-unsaved",
              surfaceClass: "p-5",
              ariaLabelledby: "align-unsaved-title",
              dismissible: false,
              children: h.div.class("space-y-4").children(
                h.div
                  .class("space-y-1")
                  .children(
                    h.h2
                      .attr("id", "align-unsaved-title")
                      .class("font-medium text-foreground")
                      .children("Unsaved changes"),
                    h.p
                      .class("text-sm text-muted-foreground")
                      .children(
                        model.pending.kind === "crop"
                          ? `Save Pos${h.props.pos} before cropping?`
                          : `Save Pos${h.props.pos} before leaving it?`,
                      ),
                    model.saveError === null
                      ? undefined
                      : h.p
                          .attr("role", "alert")
                          .class("text-sm text-destructive")
                          .children(model.saveError),
                  ),
                h.div.class("flex justify-end gap-2").children(
                  Button(h, {
                    disabled: model.saving,
                    type: "button",
                    variant: "outline",
                    onPress: AlignMessage.PendingCancelled(),
                  }).children("Cancel"),
                  Button(h, {
                    disabled: busy,
                    type: "button",
                    variant: "outline",
                    onPress: AlignMessage.SkipSaveRequested(),
                  }).children("Skip Save"),
                  Button(h, {
                    disabled: busy || frame === null,
                    type: "button",
                    onPress: AlignMessage.SaveRequested(),
                  }).children("Save"),
                ),
              ),
            }),
      ],
      right: RailSectionStack(h, {
        class:
          "[&_button]:transition-none [&_button:not([data-rail-nav]):not([data-unavailable])]:disabled:opacity-100 [&_button:not([data-rail-nav]):not([data-unavailable])]:disabled:saturate-100",
      }).children(
        FrameNavigation(h, {
          key: "align-navigation",
          position: expert
            ? {
                value: h.props.pos,
                options: scan.positions.map((value, index) => ({
                  value,
                  label: formatAxisValueLabel(scan.positions, index, scan.labels) ?? String(value),
                })),
                disabled: busy,
                onChange: (pos) => AlignMessage.PositionChanged({ pos }),
                onPrevious: previousPosition,
                onNext: nextPosition,
                previousDisabled: firstPosition,
                nextDisabled: lastPosition,
              }
            : undefined,
          channel: {
            value: h.props.channel,
            options: scan.channels.map((value, index) => ({
              value,
              label: formatAxisValueLabel(scan.channels, index) ?? String(value),
            })),
            disabled: busy,
            onChange: (channel) => AlignMessage.ChannelChanged({ channel }),
            onPrevious: AlignMessage.ChannelChanged({
              channel: scan.channels[channelIndex - 1] ?? h.props.channel,
            }),
            onNext: AlignMessage.ChannelChanged({
              channel: scan.channels[channelIndex + 1] ?? h.props.channel,
            }),
            previousDisabled: busy || channelIndex === 0,
            nextDisabled: busy || channelIndex === scan.channels.length - 1,
          },
          frame: axisNavigation(scan.times, h.props.time, (time) =>
            AlignMessage.TimeChanged({ time }),
          ),
          zPlane: expert
            ? axisNavigation(scan.zSlices, h.props.z, (z) => AlignMessage.ZChanged({ z }))
            : undefined,
          sectionAppearance: "rail",
        }),
        ContrastControl(h, {
          key: "align-contrast",
          frame: frameDisplayValue,
          contrast: model.contrast,
          contrastLocked: model.contrastLocked,
          sectionAppearance: "rail",
          onContrastChange: (contrast) => AlignMessage.ContrastChanged({ contrast }),
          onContrastLockedChange: (locked) => AlignMessage.ContrastLocked({ locked }),
        }),
        expert
          ? AlignGridRail(h, {
              key: "align-geometry",
              ...gridRailProps,
              railPart: "geometry",
            })
          : undefined,
        expert
          ? AlignDriftRail(h, {
              key: "align-drift",
              drift,
              time: h.props.time,
              times: scan.times,
              frame,
              assayDefaultTime: h.props.defaultTime,
              disabled: busy || frame === null,
              onDeltaChange: (dx, dy) =>
                AlignMessage.DriftChanged({
                  drift: setAlignDriftDelta(drift, h.props.time, h.props.defaultTime, dx, dy),
                }),
              onSetKeyframe: AlignMessage.SetKeyframe(),
              onClearKeyframe: AlignMessage.ClearKeyframe(),
              onClearDrift: AlignMessage.ClearDrift(),
              onSetReference: AlignMessage.SetReference(),
            })
          : undefined,
        AlignGridRail(h, {
          key: "align-grid",
          ...gridRailProps,
          railPart: "grid",
          onDetectGrid: (shape) => AlignMessage.DetectRequested({ shape: shape ?? null }),
        }),
        AlignToolSection(h, {
          key: "align-tools",
          mode: model.toolMode as never,
          spacingZoomLocked: model.spacingZoomLocked,
          patternZoomLocked: model.patternZoomLocked,
          placement: "rail",
          shortcutsEnabled: !busy && frame !== null,
          onModeChange: (mode) => AlignMessage.ToolChanged({ mode }),
          onSpacingZoomLockedChange: (locked) => AlignMessage.SpacingZoomLocked({ locked }),
          onPatternZoomLockedChange: (locked) => AlignMessage.PatternZoomLocked({ locked }),
        }),
        AlignSelectionRail(h, {
          key: "align-selection",
          disabled: busy || frame === null,
          frame,
          grid: effective,
          excludedPatterns: model.excludedPatterns as AlignPatternCoord[],
          visibleCounts: counts,
          manualExclusionEnabled: model.manualExclusionEnabled,
          variationExcludePreview: null,
          sectionAppearance: "rail",
          showVariationExcludeDialog: false,
          onManualExclusionEnabledChange: (enabled) =>
            AlignMessage.ManualExclusionChanged({ enabled }),
          onExcludedPatternsChange: (patterns) =>
            AlignMessage.ExcludedPatternsChanged({ patterns }),
          onVariationExclude: AlignMessage.RequestVariationExclude(),
          onApplyVariationExclude: AlignMessage.ApplyVariationExclude(),
          onCancelVariationExclude: AlignMessage.CancelVariationExclude(),
          onVariationExcludeThresholdChange: (threshold) =>
            AlignMessage.SetVariationThreshold({ threshold }),
        }),
        PanelSection(h, {
          key: "align-action",
          appearance: "rail",
          title: "Action",
          children: RailControlStack(h).children(
            Button(h, {
              class: "w-full justify-center",
              disabled: busy || frame === null,
              size: "sm",
              type: "button",
              variant: "outline",
              onPress: AlignMessage.SaveRequested(),
            }).children(model.saving ? "Saving…" : "Save"),
            Button(h, {
              class: "w-full justify-center",
              disabled: firstPosition,
              size: "sm",
              type: "button",
              variant: "outline",
              onPress: previousPosition,
            })
              .attr("data-rail-nav", "")
              .children("Back"),
            Button(h, {
              class: "w-full justify-center",
              disabled: lastPosition,
              size: "sm",
              type: "button",
              variant: "outline",
              onPress: nextPosition,
            })
              .attr("data-rail-nav", "")
              .children("Next"),
            Button(h, {
              class: "w-full justify-center",
              disabled: busy || frame === null || h.props.cropScopeError !== null,
              size: "sm",
              type: "button",
              variant: "default",
              onPress: AlignMessage.CropInspectRequested(),
            }).children("Crop"),
            cropRunning
              ? Button(h, {
                  class: "w-full justify-center",
                  size: "sm",
                  type: "button",
                  variant: "outline",
                  onPress: AlignMessage.CropCancelRequested(),
                }).children("Cancel crop")
              : undefined,
          ),
        }),
        cropProgress !== null
          ? h.div
              .class("rounded border border-border p-2 text-xs")
              .attr("data-testid", "align-crop-progress")
              .children(
                h.p.children(
                  `${cropProgress.status}: ${cropProgress.completedPositions}/${cropProgress.totalPositions} positions`,
                ),
                cropProgress.message ? h.p.children(cropProgress.message) : undefined,
              )
          : undefined,
        (h.props.cropScopeError ?? model.cropError) !== null
          ? h.p
              .attr("role", "alert")
              .class("text-xs text-destructive")
              .children(h.props.cropScopeError ?? model.cropError)
          : undefined,
      ),
    });
  },
});

export const AlignStage = AlignStageNoDeps.pipe(
  Component.provide([
    DetectAlignGrid.layer,
    SaveAlignBbox.layer,
    InspectAlignCrop.layer,
    StartAlignCrop.layer,
    CancelAlignCrop.layer,
  ]),
);

const AlignWorkspaceNoDeps = Html.component({
  name: "AlignWorkspace",
  props: Schema.Struct({
    workspacePath: Schema.String,
    source: Schema.Unknown,
    scan: Schema.Unknown,
    defaultTime: Schema.Number,
    cropScopeError: Schema.NullOr(Schema.String),
  }),
  model: AlignModelSchema,
  message: AlignMessage,
  queries: {
    savedPositions: {
      query: ReadSavedBboxPositions,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
    alignState: {
      query: ReadAlignState,
      args: ({ props, model }) => ({ workspacePath: props.workspacePath, pos: model.pos }),
    },
    cropLatest: {
      query: ReadCropLatest,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
  },
}).make({
  init: ($) => {
    const scan = $.props.scan as SourceInspection;
    return {
      templateGrid: { ...createDefaultAlignGrid(), enabled: true },
      pos: scan.positions[0] ?? 0,
      channel: scan.channels[0] ?? 0,
      time: $.props.defaultTime,
      z: scan.zSlices[0] ?? 0,
      contrastLocked: false,
      contrast: null,
    };
  },
  update: {
    PageRequested: ($) => $.model,
    LeaveFinished: ($) => $.model,
    PendingCancelled: ($) => $.model,
    SkipSaveRequested: ($) => $.model,
    FrameLoaded: ($) => $.model,
    FrameFailed: ($) => $.model,
    ContrastChanged: ($, { contrast }) => $.evolve({ contrast, contrastLocked: contrast !== null }),
    ContrastLocked: ($, { locked }) =>
      $.evolve({ contrastLocked: locked, ...(locked ? {} : { contrast: null }) }),
    GridChanged: ($) => $.model,
    DetectRequested: ($) => $.model,
    Detected: ($) => $.model,
    DetectFailed: ($) => $.model,
    ExcludedPatternsChanged: ($) => $.model,
    DriftChanged: ($) => $.model,
    GridDriftChanged: ($) => $.model,
    SetKeyframe: ($) => $.model,
    SetReference: ($) => $.model,
    ClearKeyframe: ($) => $.model,
    ClearDrift: ($) => $.model,
    ToolChanged: ($) => $.model,
    SpacingZoomLocked: ($) => $.model,
    PatternZoomLocked: ($) => $.model,
    ManualExclusionChanged: ($) => $.model,
    SaveRequested: ($) => $.model,
    SavedBbox: ($) => $.model,
    SaveFailed: ($) => $.model,
    CropInspectRequested: ($) => $.model,
    CropInspected: ($) => $.model,
    CropUnaligned: ($) => $.model,
    CropGoToUnaligned: ($) => $.model,
    CropInspectFailed: ($) => $.model,
    CropStartRequested: ($) => $.model,
    CropStarted: ($) => $.model,
    CropStartFailed: ($) => $.model,
    CropProgressed: ($) => $.model,
    CropProgressFailed: ($) => $.model,
    CropCancelRequested: ($) => $.model,
    CropMissing: ($) => $.model,
    RequestVariationExclude: ($) => $.model,
    VariationPreviewReady: ($) => $.model,
    VariationPreviewFailed: ($) => $.model,
    SetVariationThreshold: ($) => $.model,
    ApplyVariationExclude: ($) => $.model,
    CancelVariationExclude: ($) => $.model,
    Notice: ($) => $.model,
    PositionChanged: ($, { pos, templateGrid }) =>
      $.evolve({ pos, templateGrid: templateGrid ?? $.model.templateGrid }),
    ChannelChanged: ($, { channel }) => $.evolve({ channel }),
    TimeChanged: ($, { time }) => $.evolve({ time }),
    ZChanged: ($, { z }) => $.evolve({ z }),
  },
  subscriptions: ({ props, queries }) => [
    AsyncResult.isFailure(queries.cropLatest) &&
      !queries.cropLatest.waiting &&
      Subscription.make("align-retry-crop-status", props.workspacePath, (workspacePath) =>
        Stream.tick("2 seconds").pipe(
          Stream.drop(1),
          Stream.mapEffect(() => ReadCropLatest.invalidate({ workspacePath })),
          Stream.drain,
        ),
      ),
  ],
  view: (h, model) => {
    const scan = h.props.scan as SourceInspection;
    const source = h.props.source as SourceDescriptor;
    const states = AsyncResult.match(h.queries.alignState, {
      onInitial: () => ({
        state: null as SavedAlignState | null,
        error: null as string | null,
        ready: false,
      }),
      onFailure: (failure) => ({
        state: null,
        error: Option.match(AsyncResult.error(failure), {
          onNone: () => "Alignment state could not be read.",
          onSome: (error) => error.reason,
        }),
        ready: true,
      }),
      onSuccess: ({ value }) => ({ state: value, error: null, ready: true }),
    });
    const savedPositions = AsyncResult.match(h.queries.savedPositions, {
      onInitial: () => [] as ReadonlyArray<number>,
      onFailure: () => [] as ReadonlyArray<number>,
      onSuccess: ({ value }) => value,
    });
    if (!states.ready || states.error !== null || AsyncResult.isInitial(h.queries.cropLatest)) {
      return AlignStatus(
        h,
        h.props.workspacePath,
        states.error ?? "Reading alignment…",
        states.error !== null,
      );
    }

    const cropLatest = AsyncResult.value(h.queries.cropLatest);
    if (Option.isNone(cropLatest)) {
      return AlignStatus(h, h.props.workspacePath, {
        title: "Retrying crop status…",
        detail:
          Option.getOrNull(AsyncResult.error(h.queries.cropLatest))?.reason ??
          "Could not check whether a crop is already running.",
      });
    }

    return AlignStage(h, {
      key: `align-stage-${model.pos}`,
      props: {
        workspacePath: h.props.workspacePath,
        source,
        scan,
        pos: model.pos,
        channel: model.channel,
        time: model.time,
        z: model.z,
        defaultTime: h.props.defaultTime,
        savedState: states.state,
        templateGrid: model.templateGrid,
        savedInitially: savedPositions.includes(model.pos),
        cropScopeError: h.props.cropScopeError,
        cropLatest: cropLatest.value,
        initialContrastLocked: model.contrastLocked,
        initialContrast: model.contrast,
      },
      onEmit: {
        PositionChanged: ({ pos, templateGrid }) =>
          AlignMessage.PositionChanged({ pos, templateGrid }),
        ChannelChanged: ({ channel }) => AlignMessage.ChannelChanged({ channel }),
        TimeChanged: ({ time }) => AlignMessage.TimeChanged({ time }),
        ZChanged: ({ z }) => AlignMessage.ZChanged({ z }),
        ContrastPersisted: ({ contrast, locked }) =>
          locked
            ? AlignMessage.ContrastChanged({ contrast })
            : AlignMessage.ContrastLocked({ locked: false }),
      },
    });
  },
});

export const AlignWorkspace = AlignWorkspaceNoDeps.pipe(
  Component.provide([ReadSavedBboxPositions.layer, ReadAlignState.layer, ReadCropLatest.layer]),
);

function AlignStatus<M>(
  h: Html.H<M>,
  workspacePath: string,
  message: string | StageMessageOptions,
  error = false,
) {
  const options =
    typeof message === "string"
      ? error
        ? isMissingData(message)
          ? missingData
          : { title: "Could not load acquisition", detail: message, action: "Metadata" as const }
        : { title: message }
      : message;
  return ProductShell(h, {
    active: "align",
    workspacePath,
    showExpert: true,
    contentClass: "h-full items-center justify-center",
    right: IdleAlignRailHostView(h),
    children: StageMessage(h, { ...options, workspacePath }),
  });
}

const AlignSessionNoDeps = Html.component({
  name: "AlignSession",
  props: Schema.Struct({
    workspacePath: Schema.String,
    document: Schema.Unknown,
  }),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    source: {
      query: ReadSourceInspection,
      args: ({ props }) => {
        const source = sourceFromDocument(props.document as AssayDocument);
        return source === null
          ? undefined
          : {
              kind: source.source.kind,
              path: source.source.path,
              subfolderTemplate: source.source.subfolderTemplate ?? null,
              filenameTemplate: source.source.filenameTemplate ?? null,
            };
      },
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) =>
    AsyncResult.match(h.queries.source, {
      onInitial: () => AlignStatus(h, h.props.workspacePath, "Inspecting source…"),
      onFailure: (failure) =>
        AlignStatus(
          h,
          h.props.workspacePath,
          Option.match(AsyncResult.error(failure), {
            onNone: () => "The source could not be inspected.",
            onSome: (error) => error.reason,
          }),
          true,
        ),
      onSuccess: ({ value }) => {
        const document = h.props.document as AssayDocument;
        const summary = document.summary;
        const source = sourceFromDocument(document);
        if (source === null || summary === null) {
          return AlignStatus(
            h,
            h.props.workspacePath,
            "This assay has no readable source positions for Align.",
            true,
          );
        }
        const catalog = catalogFromScan(summary.data.type, {
          positions: [...value.positions],
          positionLabels: [...value.labels],
        });
        const samples = summary.samples.filter((sample) => sample.positions.trim() !== "");
        const assayPositions = new Set<number>(samples.length === 0 ? value.positions : []);
        let cropScopeError: string | null = null;
        if (catalog !== null) {
          for (const sample of samples) {
            if (
              !isValidStoredPositions(sample.positions) ||
              storedPositionRanges(sample.positions).some(
                ({ start, end }) => end - start >= catalog.ids.length,
              )
            ) {
              cropScopeError ??= `Sample "${sample.name}" does not select valid positions in this acquisition.`;
              continue;
            }
            const resolved = resolveStoredFileIds(
              sample.positions,
              summary.positionIndexVersion,
              catalog,
            );
            if (!resolved.ok || resolved.ids.length === 0) {
              cropScopeError ??= `Sample "${sample.name}" does not select valid positions in this acquisition.`;
              continue;
            }
            for (const pos of resolved.ids) assayPositions.add(pos);
          }
        }
        const entries = value.positions.flatMap((pos, index) =>
          assayPositions.has(pos) ? [{ pos, label: value.labels[index] ?? String(pos) }] : [],
        );
        if (entries.length === 0) {
          return AlignStatus(h, h.props.workspacePath, {
            title: "Data not found",
            detail:
              cropScopeError ??
              "None of the positions in Metadata are in this source. Check the sample positions.",
            action: "Metadata",
          });
        }
        return AlignWorkspace(h, {
          key: `align-workspace-${h.props.workspacePath}`,
          props: {
            workspacePath: h.props.workspacePath,
            source: source.source,
            scan: {
              ...value,
              positions: entries.map(({ pos }) => pos),
              labels: entries.map(({ label }) => label),
            },
            defaultTime:
              (summary.type === ASSAY_TYPE.TRANSFECTION ? value.times.at(-1) : value.times[0]) ?? 0,
            cropScopeError,
          },
        });
      },
    }),
});

export const AlignSession = AlignSessionNoDeps.pipe(
  Component.provide([ReadSourceInspection.layer]),
);

export const AlignPageNoDeps = Html.component({
  name: "AlignPage",
  props: Schema.Struct({ workspacePath: Schema.String }),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    assay: {
      query: ReadAssayDocument,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) =>
    AsyncResult.match(h.queries.assay, {
      onInitial: () => AlignStatus(h, h.props.workspacePath, "Reading assay.json…"),
      onFailure: (failure) =>
        AlignStatus(
          h,
          h.props.workspacePath,
          Option.match(AsyncResult.error(failure), {
            onNone: () => "assay.json could not be read.",
            onSome: (error) => error.reason,
          }),
          true,
        ),
      onSuccess: ({ value }) =>
        !value.json.trim()
          ? AlignStatus(h, h.props.workspacePath, noAssay("align"))
          : value.valid && sourceFromDocument(value) === null
            ? AlignStatus(h, h.props.workspacePath, missingData)
            : value.valid
              ? AlignSession(h, {
                  key: `align-session-${h.props.workspacePath}`,
                  props: { workspacePath: h.props.workspacePath, document: value },
                })
              : AlignStatus(
                  h,
                  h.props.workspacePath,
                  "Fix assay.json in Metadata before aligning.",
                  true,
                ),
    }),
});

export const AlignPage = AlignPageNoDeps.pipe(Component.provide(ReadAssayDocument.layer));

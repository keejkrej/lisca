import { Component, Subscription } from "@effect/ui";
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
  initialVariationExcludeThreshold,
  findAlignGridPatternAtPoint,
  isAlignDriftTranslationEditable,
  normalizeAlignGridState,
  rebaseAlignDriftReference,
  setAlignDriftDelta,
  upsertAlignDriftKeyframe,
  type FrameResult,
} from "@lisca/utils";
import { Button } from "@lisca/ui/button";
import { PanelSection, RailControlStack, RailSectionStack } from "@lisca/ui/patterns";
import { Effect, Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import {
  CancelAlignCrop,
  DetectAlignGrid,
  InspectAlignCrop,
  SaveAlignBbox,
  StartAlignCrop,
} from "../align-commands";
import { AlignMessage } from "../align-messages";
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
  toNavigationOptions,
} from "../instrument";
import { ReadAssayDocument, ReadSourceInspection, ReadWorkspaceOverview } from "../queries";
import { ProductShell } from "../components/product-shell";
import {
  CropPositionSchema,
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

const AlignModelSchema = Schema.Struct({
  pos: Schema.Number,
  channel: Schema.Number,
  time: Schema.Number,
  z: Schema.Number,
});

const StageModelSchema = Schema.Struct({
  frame: Schema.NullOr(Schema.Unknown),
  grid: Schema.Unknown,
  drift: Schema.NullOr(Schema.Unknown),
  excludedPatterns: Schema.Array(Schema.Unknown),
  detectCsv: Schema.NullOr(Schema.String),
  variationPreview: Schema.NullOr(Schema.Unknown),
  variationThreshold: Schema.Number,
  variationLoading: Schema.Boolean,
  detectReport: Schema.String,
  detectLowConfidence: Schema.Boolean,
  detecting: Schema.Boolean,
  saving: Schema.Boolean,
  saved: Schema.Boolean,
  status: Schema.String,
  toolMode: Schema.String,
  spacingZoomLocked: Schema.Boolean,
  patternZoomLocked: Schema.Boolean,
  manualExclusionEnabled: Schema.Boolean,
  contrastLocked: Schema.Boolean,
  contrast: Schema.NullOr(Schema.Struct({ min: Schema.Number, max: Schema.Number })),
  cropConfirm: Schema.NullOr(CropPositionSchema),
  cropProgress: Schema.NullOr(CropProgressSchema),
  cropRequestId: Schema.NullOr(Schema.String),
  cropError: Schema.NullOr(Schema.String),
  cropSeq: Schema.Number,
});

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
): FrameResult | null =>
  frame === null
    ? null
    : {
        width: frame.width,
        height: frame.height,
        pixels: frame.pixels,
        pixelType: "uint16",
        contrastDomain: { min: frame.contrastMin, max: frame.contrastMax },
        suggestedContrast: { min: frame.contrastMin, max: frame.contrastMax },
        ...(contrast === null ? {} : { appliedContrast: contrast }),
      };

const sameCoord = (left: AlignPatternCoord, right: AlignPatternCoord) =>
  left.i === right.i && left.j === right.j;

const sourceLabel = (source: SourceDescriptor) => `${source.kind}: ${source.path}`;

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
    savedState: Schema.NullOr(Schema.Unknown),
    savedInitially: Schema.Boolean,
    cropLatest: Schema.NullOr(CropProgressSchema),
  }),
  model: StageModelSchema,
  message: AlignMessage,
}).make({
  init: ($) => {
    const saved = $.props.savedState as SavedAlignState | null;
    return {
      frame: null,
      grid: saved?.grid ?? createDefaultAlignGrid(),
      drift: saved?.drift ?? null,
      excludedPatterns: saved ? [...saved.excludedPatterns] : [],
      detectCsv: null,
      variationPreview: null,
      variationThreshold: 0,
      variationLoading: false,
      detectReport: "",
      detectLowConfidence: false,
      detecting: false,
      saving: false,
      saved: $.props.savedInitially,
      status: saved ? "Loaded saved alignment." : "No saved alignment for this Position yet.",
      toolMode: "select",
      spacingZoomLocked: false,
      patternZoomLocked: false,
      manualExclusionEnabled: false,
      contrastLocked: false,
      contrast: null,
      cropConfirm: null,
      cropProgress: ($.props.cropLatest as CropProgress | null) ?? null,
      cropRequestId: null,
      cropError: null,
      cropSeq: 0,
    };
  },
  update: {
    FrameLoaded: ($, { frame }) => $.evolve({ frame, status: "Frame loaded." }),
    FrameFailed: ($, { reason }) => $.evolve({ status: reason }),
    ContrastChanged: ($, { contrast }) =>
      $.evolve({
        contrast,
        contrastLocked: contrast !== null,
        status: "Display contrast changed.",
      }),
    ContrastLocked: ($, { locked }) => $.evolve({ contrastLocked: locked }),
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
        detectCsv: detected.csv,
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
    ToolChanged: ($, { mode }) => $.evolve({ toolMode: mode }),
    SpacingZoomLocked: ($, { locked }) => $.evolve({ spacingZoomLocked: locked }),
    PatternZoomLocked: ($, { locked }) => $.evolve({ patternZoomLocked: locked }),
    ManualExclusionChanged: ($, { enabled }) => $.evolve({ manualExclusionEnabled: enabled }),
    SaveRequested: ($) => {
      const frame = $.model.frame as LoadedFrame | null;
      const grid = $.model.grid as AlignGridState;
      if (frame === null || !grid.enabled) {
        return $.evolve({ status: "Detect or place an enabled grid before saving." });
      }
      const effective = effectiveAlignGrid(grid, $.model.drift as AlignDrift | null, $.props.time);
      const display = frameDisplay(frame, null);
      const csv =
        display === null
          ? ""
          : buildBboxCsv(display, effective, $.model.excludedPatterns as AlignPatternCoord[]);
      return $.evolve({ saving: true, status: "Saving bbox and alignment…" }).run(
        SaveAlignBbox.make({
          workspacePath: $.props.workspacePath,
          pos: $.props.pos,
          csv,
          grid: $.model.grid,
          excludedPatterns: $.model.excludedPatterns,
          drift: $.model.drift,
          overwrite: true,
        }),
      );
    },
    SavedBbox: ($, { result }) =>
      $.evolve({
        saving: false,
        saved: true,
        status: `Saved bbox and alignment to ${result.bboxPath}.`,
      }),
    SaveFailed: ($, { reason }) => $.evolve({ saving: false, status: reason }),
    CropInspectRequested: ($) =>
      $.evolve({ status: "Inspecting crop position…" }).run(
        InspectAlignCrop.make({
          workspacePath: $.props.workspacePath,
          source: $.props.source,
          pos: $.props.pos,
        }),
      ),
    CropInspected: ($, { position }) =>
      $.evolve({ cropConfirm: position, status: "Crop position inspected." }),
    CropInspectFailed: ($, { reason }) => $.evolve({ cropError: reason, status: reason }),
    CropStartRequested: ($) => {
      if ($.model.cropConfirm === null) return $.model;
      // Include the workspace identity and a fresh attempt nonce: switching
      // workspaces must not reuse a Position's request id from another run.
      const requestId = alignCropRequestId($.props.workspacePath, $.props.pos);
      return $.evolve({
        cropSeq: $.model.cropSeq + 1,
        cropConfirm: null,
        cropError: null,
        cropRequestId: requestId,
        status: "Starting crop…",
      }).run(
        StartAlignCrop.make({
          workspacePath: $.props.workspacePath,
          source: $.props.source,
          positions: [$.props.pos],
          requestId,
          overwrite: $.model.cropConfirm.roiExists,
        }),
      );
    },
    CropStarted: ($, { requestId }) =>
      $.evolve({ cropRequestId: requestId, status: "Crop queued." }),
    CropStartFailed: ($, { reason }) =>
      $.evolve({ cropRequestId: null, cropError: reason, status: reason }),
    CropProgressed: ($, { progress }) =>
      $.evolve({ cropProgress: progress, status: progress.message ?? `Crop ${progress.status}.` }),
    CropProgressFailed: ($, { reason }) =>
      $.evolve({ cropError: reason, cropRequestId: null, status: reason }),
    CropCancelled: ($) =>
      $.evolve({ cropRequestId: null, cropProgress: null, status: "Crop cancelled." }),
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
    CanvasPointClicked: ($, { x, y }) => {
      if (!$.model.manualExclusionEnabled) return $.model;
      const grid = effectiveAlignGrid(
        $.model.grid as AlignGridState,
        $.model.drift as AlignDrift | null,
        $.props.time,
      );
      const frame = $.model.frame as LoadedFrame | null;
      if (frame === null) return $.model;
      const pattern = findAlignGridPatternAtPoint(frame, grid, x, y);
      if (pattern === null) return $.model;
      const coord = { i: pattern.i, j: pattern.j };
      const exists = ($.model.excludedPatterns as ReadonlyArray<AlignPatternCoord>).some((entry) =>
        sameCoord(entry, coord),
      );
      const excludedPatterns = exists
        ? ($.model.excludedPatterns as ReadonlyArray<AlignPatternCoord>).filter(
            (entry) => !sameCoord(entry, coord),
          )
        : [...($.model.excludedPatterns as ReadonlyArray<AlignPatternCoord>), coord];
      return $.evolve({ excludedPatterns: [...excludedPatterns] });
    },
    PositionChanged: ($) => $.model,
    ChannelChanged: ($) => $.model,
    TimeChanged: ($) => $.model,
    ZChanged: ($) => $.model,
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
            Subscription.make("align-crop-progress", $.model.cropRequestId, (requestId) =>
              Stream.unwrap(
                Effect.gen(function* () {
                  const api = yield* FullstackApi;
                  return Stream.tick("400 millis").pipe(
                    Stream.mapEffect(() => api.cropProgress(requestId)),
                    Stream.filter((progress): progress is CropProgress => progress !== null),
                    Stream.map((progress) => AlignMessage.CropProgressed({ progress })),
                    Stream.catch((error) =>
                      Stream.make(AlignMessage.CropProgressFailed({ reason: error.reason })),
                    ),
                    Stream.takeUntil(
                      (message) =>
                        message._tag === "CropProgressed" &&
                        ["completed", "error", "cancelled"].includes(message.progress.status),
                    ),
                  );
                }),
              ),
            ),
          ];
    return [frameSubscription, ...cropSubscription];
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
    const busy = model.saving || model.detecting || model.cropRequestId !== null;
    const cropRunning =
      cropProgress !== null && ["queued", "running"].includes(cropProgress.status);
    const position = model.cropConfirm;

    return h.div.class("contents").children(
      h.div.class("flex min-h-0 flex-1 flex-col gap-3 p-3").children(
        h.div
          .class("flex items-center justify-between gap-2")
          .children(
            h.span
              .class("text-xs uppercase tracking-wide text-muted-foreground")
              .children(sourceLabel(h.props.source as SourceDescriptor)),
            h.span
              .class("text-xs text-muted-foreground")
              .attr("data-testid", "align-status")
              .children(model.status),
          ),
        h.div.class("min-h-0 flex-1").children(
          AlignCanvas(h, {
            frame: frameDisplayValue,
            grid: effective,
            excludedPatterns: model.excludedPatterns as AlignPatternCoord[],
            toolMode: model.toolMode as never,
            cursor: model.manualExclusionEnabled ? "pointer" : undefined,
            onVirtualPointerDown: (event) =>
              event.framePoint === null
                ? undefined
                : AlignMessage.CanvasPointClicked({
                    x: event.framePoint.x,
                    y: event.framePoint.y,
                  }),
          }),
        ),
      ),
      h.aside
        .class("flex w-[20rem] shrink-0 flex-col overflow-auto border-l border-border p-3")
        .children(
          RailSectionStack(h).children(
            FrameNavigation(h, {
              key: "align-navigation",
              position: undefined,
              channel: undefined,
              frame: {
                value: h.props.time,
                min: 0,
                max: Math.max(0, ((h.props.scan as SourceInspection).times.length || 1) - 1),
                step: 1,
                axisValues: (h.props.scan as SourceInspection).times,
                disabled: busy,
                onCommit: (time) => AlignMessage.TimeChanged({ time }),
                onPrevious: AlignMessage.TimeChanged({ time: Math.max(0, h.props.time - 1) }),
                onNext: AlignMessage.TimeChanged({ time: h.props.time + 1 }),
              },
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
            AlignGridRail(h, {
              key: "align-grid",
              grid,
              shownTranslation: { tx: effective.tx, ty: effective.ty },
              translationEditable: isAlignDriftTranslationEditable(drift, h.props.time),
              disabled: busy,
              detecting: model.detecting,
              detectReport: model.detectReport,
              detectLowConfidence: model.detectLowConfidence,
              sectionAppearance: "rail",
              onGridChange: (next) => AlignMessage.GridChanged({ grid: next }),
              onTranslationDelta: (dx, dy) => {
                const adjusted = adjustAlignDriftTranslation(grid, drift, h.props.time, dx, dy);
                return AlignMessage.GridDriftChanged({
                  grid: adjusted.grid,
                  drift: adjusted.drift,
                });
              },
              onDetectGrid: (shape) => AlignMessage.DetectRequested({ shape: shape ?? null }),
            }),
            AlignDriftRail(h, {
              key: "align-drift",
              drift,
              time: h.props.time,
              times: (h.props.scan as SourceInspection).times,
              frame,
              assayDefaultTime: (h.props.scan as SourceInspection).times[0] ?? null,
              disabled: busy,
              onDeltaChange: (dx, dy) =>
                AlignMessage.DriftChanged({
                  drift: setAlignDriftDelta(
                    drift,
                    h.props.time,
                    (h.props.scan as SourceInspection).times[0] ?? null,
                    dx,
                    dy,
                  ),
                }),
              onSetKeyframe: AlignMessage.SetKeyframe(),
              onClearKeyframe: AlignMessage.ClearKeyframe(),
              onClearDrift: AlignMessage.ClearDrift(),
              onSetReference: AlignMessage.SetReference(),
            }),
            AlignToolSection(h, {
              key: "align-tools",
              mode: model.toolMode as never,
              spacingZoomLocked: model.spacingZoomLocked,
              patternZoomLocked: model.patternZoomLocked,
              placement: "rail",
              shortcutsEnabled: true,
              onModeChange: (mode) => AlignMessage.ToolChanged({ mode }),
              onSpacingZoomLockedChange: (locked) => AlignMessage.SpacingZoomLocked({ locked }),
              onPatternZoomLockedChange: (locked) => AlignMessage.PatternZoomLocked({ locked }),
            }),
            AlignSelectionRail(h, {
              key: "align-selection",
              disabled: busy,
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
                  disabled: busy || model.detectCsv === null,
                  size: "sm",
                  type: "button",
                  variant: "outline",
                  onPress: AlignMessage.SaveRequested(),
                }).children(model.saving ? "Saving…" : "Save"),
                Button(h, {
                  class: "w-full justify-center",
                  disabled: busy || !model.saved,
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
                      onPress: AlignMessage.CropCancelled(),
                    }).children("Cancel crop")
                  : undefined,
              ),
            }),
            position !== null
              ? PanelSection(h, {
                  key: "align-crop-confirm",
                  appearance: "rail",
                  title: "Crop Position",
                  children: RailControlStack(h).children(
                    h.p
                      .class("text-xs text-muted-foreground")
                      .children(
                        position.skipped
                          ? "This Position's bbox is empty; crop will skip it."
                          : `${position.roiPages} ROI page(s) will be written.${position.roiExists ? " Existing ROI output will be replaced." : ""}`,
                      ),
                    h.div.class("grid grid-cols-2 gap-2").children(
                      Button(h, {
                        size: "sm",
                        variant: "outline",
                        onPress: AlignMessage.CropCancelled(),
                      }).children("Cancel"),
                      Button(h, {
                        size: "sm",
                        variant: "default",
                        onPress: AlignMessage.CropStartRequested(),
                      }).children("Start crop"),
                    ),
                  ),
                })
              : undefined,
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
            model.cropError !== null
              ? h.p
                  .attr("role", "alert")
                  .class("text-xs text-destructive")
                  .children(model.cropError)
              : undefined,
          ),
        ),
    );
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
      pos: scan.positions[0] ?? 0,
      channel: scan.channels[0] ?? 0,
      time: scan.times[0] ?? 0,
      z: scan.zSlices[0] ?? 0,
    };
  },
  update: {
    FrameLoaded: ($) => $.model,
    FrameFailed: ($) => $.model,
    ContrastChanged: ($) => $.model,
    ContrastLocked: ($) => $.model,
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
    CropInspectFailed: ($) => $.model,
    CropStartRequested: ($) => $.model,
    CropStarted: ($) => $.model,
    CropStartFailed: ($) => $.model,
    CropProgressed: ($) => $.model,
    CropProgressFailed: ($) => $.model,
    CropCancelled: ($) => $.model,
    RequestVariationExclude: ($) => $.model,
    VariationPreviewReady: ($) => $.model,
    VariationPreviewFailed: ($) => $.model,
    SetVariationThreshold: ($) => $.model,
    ApplyVariationExclude: ($) => $.model,
    CancelVariationExclude: ($) => $.model,
    Notice: ($) => $.model,
    CanvasPointClicked: ($) => $.model,
    PositionChanged: ($, { pos }) => $.evolve({ pos }),
    ChannelChanged: ($, { channel }) => $.evolve({ channel }),
    TimeChanged: ($, { time }) => $.evolve({ time }),
    ZChanged: ($, { z }) => $.evolve({ z }),
  },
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
    const cropLatest = AsyncResult.match(h.queries.cropLatest, {
      onInitial: () => null as CropProgress | null,
      onFailure: () => null as CropProgress | null,
      onSuccess: ({ value }) => value,
    });
    const positionOptions = toNavigationOptions(scan.positions);
    const channelOptions = toNavigationOptions(scan.channels);
    const timeOptions = scan.times;
    const posIndex = Math.max(0, scan.positions.indexOf(model.pos));
    const channelIndex = Math.max(0, scan.channels.indexOf(model.channel));
    const timeIndex = Math.max(0, scan.times.indexOf(model.time));
    const zIndex = Math.max(0, scan.zSlices.indexOf(model.z));

    return h.div.class("contents").children(
      h.aside
        .class("flex w-[20rem] shrink-0 flex-col gap-2 overflow-auto border-r border-border p-3")
        .children(
          RailSectionStack(h).children(
            FrameNavigation(h, {
              key: "align-navigation",
              position: {
                value: model.pos,
                options: positionOptions,
                onChange: (value) => AlignMessage.PositionChanged({ pos: value }),
                onPrevious: AlignMessage.PositionChanged({
                  pos: scan.positions[Math.max(0, posIndex - 1)] ?? model.pos,
                }),
                onNext: AlignMessage.PositionChanged({
                  pos:
                    scan.positions[Math.min(scan.positions.length - 1, posIndex + 1)] ?? model.pos,
                }),
                previousDisabled: posIndex <= 0,
                nextDisabled: posIndex >= scan.positions.length - 1,
              },
              channel: {
                value: model.channel,
                options: channelOptions,
                onChange: (value) => AlignMessage.ChannelChanged({ channel: value }),
                onPrevious: AlignMessage.ChannelChanged({
                  channel: scan.channels[Math.max(0, channelIndex - 1)] ?? model.channel,
                }),
                onNext: AlignMessage.ChannelChanged({
                  channel:
                    scan.channels[Math.min(scan.channels.length - 1, channelIndex + 1)] ??
                    model.channel,
                }),
                previousDisabled: channelIndex <= 0,
                nextDisabled: channelIndex >= scan.channels.length - 1,
              },
              frame: {
                value: model.time,
                min: 0,
                max: Math.max(0, timeOptions.length - 1),
                step: 1,
                axisValues: timeOptions,
                onCommit: (time) => AlignMessage.TimeChanged({ time }),
                onPrevious: AlignMessage.TimeChanged({
                  time: timeOptions[Math.max(0, timeIndex - 1)] ?? model.time,
                }),
                onNext: AlignMessage.TimeChanged({
                  time: timeOptions[Math.min(timeOptions.length - 1, timeIndex + 1)] ?? model.time,
                }),
                previousDisabled: timeIndex <= 0,
                nextDisabled: timeIndex >= timeOptions.length - 1,
              },
              zPlane: {
                value: model.z,
                min: 0,
                max: Math.max(0, scan.zSlices.length - 1),
                step: 1,
                axisValues: scan.zSlices,
                onCommit: (z) => AlignMessage.ZChanged({ z }),
                onPrevious: AlignMessage.ZChanged({
                  z: scan.zSlices[Math.max(0, zIndex - 1)] ?? model.z,
                }),
                onNext: AlignMessage.ZChanged({
                  z: scan.zSlices[Math.min(scan.zSlices.length - 1, zIndex + 1)] ?? model.z,
                }),
                previousDisabled: zIndex <= 0,
                nextDisabled: zIndex >= scan.zSlices.length - 1,
              },
              sectionAppearance: "rail",
            }),
            h.p
              .class("text-xs text-muted-foreground")
              .children(
                `Saved bbox positions: ${savedPositions.length === 0 ? "none" : savedPositions.join(", ")}`,
              ),
          ),
        ),
      h.div.class("flex min-h-0 flex-1 flex-col").children(
        states.ready
          ? states.error === null
            ? AlignStage(h, {
                key: `align-stage-${model.pos}:${states.state === null ? "new" : "saved"}`,
                props: {
                  workspacePath: h.props.workspacePath,
                  source,
                  scan,
                  pos: model.pos,
                  channel: model.channel,
                  time: model.time,
                  z: model.z,
                  savedState: states.state,
                  savedInitially: savedPositions.includes(model.pos),
                  cropLatest,
                },
              })
            : h.p.class("p-4 text-sm text-destructive").children(states.error)
          : h.p.class("p-4 text-sm text-muted-foreground").children("Reading alignment…"),
      ),
    );
  },
});

export const AlignWorkspace = AlignWorkspaceNoDeps.pipe(
  Component.provide([ReadSavedBboxPositions.layer, ReadAlignState.layer, ReadCropLatest.layer]),
);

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
      onInitial: () =>
        h.p.class("p-4 text-sm text-muted-foreground").children("Inspecting source…"),
      onFailure: (failure) =>
        h.p.class("p-4 text-sm text-destructive").children(
          Option.match(AsyncResult.error(failure), {
            onNone: () => "The source could not be inspected.",
            onSome: (error) => error.reason,
          }),
        ),
      onSuccess: ({ value }) => {
        const source = sourceFromDocument(h.props.document as AssayDocument);
        if (source === null || value.positions.length === 0) {
          return h.p
            .class("p-4 text-sm text-destructive")
            .children("This assay has no readable source positions for Align.");
        }
        return AlignWorkspace(h, {
          key: `align-workspace-${h.props.workspacePath}`,
          props: {
            workspacePath: h.props.workspacePath,
            source: source.source,
            scan: value,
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
    workspace: {
      query: ReadWorkspaceOverview,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
    assay: {
      query: ReadAssayDocument,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) => {
    const content = AsyncResult.match(h.queries.assay, {
      onInitial: () =>
        h.p.class("p-4 text-sm text-muted-foreground").children("Reading assay.json…"),
      onFailure: (failure) =>
        h.p.class("p-4 text-sm text-destructive").children(
          Option.match(AsyncResult.error(failure), {
            onNone: () => "assay.json could not be read.",
            onSome: (error) => error.reason,
          }),
        ),
      onSuccess: ({ value }) =>
        value.valid || value.json.trim() === ""
          ? AlignSession(h, {
              key: `align-session-${h.props.workspacePath}`,
              props: { workspacePath: h.props.workspacePath, document: value },
            })
          : h.p
              .class("p-4 text-sm text-destructive")
              .children("Fix assay.json in Metadata before aligning."),
    });
    return ProductShell(h, {
      active: "align",
      workspacePath: h.props.workspacePath,
      children: content,
    });
  },
});

export const AlignPage = AlignPageNoDeps.pipe(
  Component.provide([ReadWorkspaceOverview.layer, ReadAssayDocument.layer]),
);

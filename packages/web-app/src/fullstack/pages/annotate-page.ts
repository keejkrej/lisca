import { Command, Component, Router, Subscription } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Button } from "@lisca/ui/button";
import {
  AnnotationComparisonGrid,
  AnnotationComparisonToolbar,
  AnnotationControlRail,
  AnnotationToolGrid,
  buildAnnotationToolActions,
  CanvasToastStack,
  ContrastControl,
  LabelCreationDialog,
  RoiFrameNavigation,
  type RoiFrameSelection,
} from "@lisca/instrument";
import { ModalScrim, PanelSection, RailControlStack } from "@lisca/ui/patterns";
import { StageCanvas, ViewportCard } from "@lisca/ui/shell";
import {
  computeAutoContrast,
  contrastForFrameChange,
  deriveAutoContrast,
  selectedIndex,
} from "@lisca/utils";
import { Effect, Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import {
  AnnotateMessage,
  AnnotationModeSchema,
  AnnotationSelectionSchema,
  AnnotationSnapshotSchema,
  AnnotationToolSchema,
  ComparisonColumnsSchema,
  PendingAnnotationNavigation,
  type AnnotateMessage as AnnotateMessageType,
} from "../annotate-messages";
import {
  SaveAnnotationLabels,
  SaveRoiAnnotation,
  SmartSegment,
  StartAnalysis,
} from "../annotate-commands";
import { ReadAnnotationLabels, ReadMeasuredScan, ReadRoiWorkspace } from "../annotate-queries";
import {
  annotationComparisonPage,
  comparisonContrastFrame,
  subscribeAnnotationComparison,
  type AnnotationComparisonTile,
} from "../annotation-comparison";
import { FullstackApi } from "../api";
import { IdleAnnotateRailHostView } from "../components/idle-stage-shell";
import {
  StageMessage,
  missingData,
  isMissingData,
  noAssay,
  type StageMessageOptions,
} from "../components/stage-message";
import { ProductExpertMode, ProductShell } from "../components/product-shell";
import { AnnotationCanvas } from "../instrument";
import { decodeMaskPng } from "../mask-png";
import { ReadAssayDocument } from "../queries";
import { FullstackRoute } from "../routes";
import { commitSmartMask } from "../smart-mask";
import { stageShortcuts } from "../stage-shortcuts";
import { guardUnsavedEdits } from "../unsaved-edits";
import {
  MeasuredFrameSchema,
  type AnnotationLabel,
  type LoadedFrame,
  type LoadedRoiAnnotation,
  type RoiWorkspaceScan,
  type SmartSegmentPoint,
} from "../types";

const AnnotateModelSchema = Schema.Struct({
  pos: Schema.Number,
  roi: Schema.Number,
  channel: Schema.Number,
  time: Schema.Number,
  z: Schema.Number,
  frame: Schema.NullOr(Schema.Unknown),
  frameError: Schema.NullOr(Schema.String),
  labels: Schema.Array(Schema.Unknown),
  activeLabelId: Schema.NullOr(Schema.String),
  classificationLabelId: Schema.NullOr(Schema.String),
  mode: AnnotationModeSchema,
  tool: AnnotationToolSchema,
  brushSize: Schema.Number,
  opacity: Schema.Number,
  contrast: Schema.NullOr(Schema.Struct({ min: Schema.Number, max: Schema.Number })),
  contrastLocked: Schema.Boolean,
  comparing: Schema.Boolean,
  comparisonColumns: ComparisonColumnsSchema,
  comparisonPage: Schema.NullOr(Schema.Number),
  comparisonRevision: Schema.Number,
  comparisonResult: Schema.NullOr(
    Schema.Struct({ key: Schema.String, tiles: Schema.Array(Schema.Unknown) }),
  ),
  mask: AnnotationSnapshotSchema.fields.mask,
  history: Schema.Array(AnnotationSnapshotSchema),
  future: Schema.Array(AnnotationSnapshotSchema),
  saved: AnnotationSnapshotSchema,
  dirty: Schema.Boolean,
  annotationDirty: Schema.Boolean,
  submitted: Schema.NullOr(AnnotationSnapshotSchema),
  startingAnalysis: Schema.Boolean,
  labelDialogOpen: Schema.Boolean,
  labelError: Schema.NullOr(Schema.String),
  savingLabels: Schema.Boolean,
  pending: Schema.NullOr(PendingAnnotationNavigation),
  leaveApproved: Schema.Boolean,
  smartPrompts: Schema.Array(Schema.Unknown),
  smartLoading: Schema.Boolean,
  lastMaskSource: Schema.String,
  notice: Schema.String,
});

type AnnotateModel = typeof AnnotateModelSchema.Type;

const annotationBusy = (model: AnnotateModel) =>
  model.frame === null || model.submitted !== null || model.smartLoading || model.startingAnalysis;

function annotationNavigation(scan: RoiWorkspaceScan, model: AnnotateModel) {
  const sites = scan.positions.flatMap(({ pos, rois }) => rois.map(({ roi }) => ({ pos, roi })));
  const site = sites.findIndex((entry) => entry.pos === model.pos && entry.roi === model.roi);
  const selectFrame = (patch: Partial<RoiFrameSelection>): AnnotateMessageType => {
    const next = scan.positions.find((entry) => entry.pos === (patch.pos ?? model.pos));
    if (next === undefined) return AnnotateMessage.Notice({ text: "No ROI position selected." });
    const roi = patch.roi === null ? next.rois[0]?.roi : (patch.roi ?? model.roi);
    const channel = patch.channel ?? model.channel;
    return AnnotateMessage.SelectionChanged({
      pos: next.pos,
      roi: next.rois.find((entry) => entry.roi === roi)?.roi ?? next.rois[0]?.roi ?? 0,
      channel: next.channels.includes(channel) ? channel : (next.channels[0] ?? 0),
      time: next.times[patch.timeIndex ?? selectedIndex(next.times, model.time)] ?? 0,
      z: next.zSlices[patch.zIndex ?? selectedIndex(next.zSlices, model.z)] ?? 0,
    });
  };
  const previous = sites[site - 1];
  const next = sites[site + 1];

  return { selectFrame, previous, next };
}

function annotationShortcuts(scan: RoiWorkspaceScan, model: AnnotateModel) {
  const { selectFrame, previous, next } = annotationNavigation(scan, model);
  return stageShortcuts<AnnotateMessageType>(
    {
      s: model.annotationDirty ? AnnotateMessage.SaveRequested() : undefined,
      a: AnnotateMessage.RequestedAnalysis(),
      ArrowLeft: previous ? selectFrame(previous) : undefined,
      ArrowRight: next ? selectFrame(next) : undefined,
    },
    !annotationBusy(model) && !model.pending && !model.labelDialogOpen && !model.comparing,
  );
}

const frameDisplay = (frame: LoadedFrame | null, contrast: AnnotateModel["contrast"] = null) => {
  if (frame === null) return null;
  const domain = { min: frame.contrastMin, max: frame.contrastMax };
  return {
    width: frame.width,
    height: frame.height,
    pixels: frame.pixels,
    pixelType: "uint16" as const,
    contrastDomain: domain,
    suggestedContrast: computeAutoContrast(frame.pixels, domain),
    appliedContrast: contrast ?? domain,
  };
};

const emptyMask = (frame: LoadedFrame | null): Uint8Array =>
  new Uint8Array(frame === null ? 0 : frame.width * frame.height);

const isMask = (value: unknown): value is Uint8Array => value instanceof Uint8Array;

function loadAnnotationMask(frame: LoadedFrame, mask: LoadedRoiAnnotation["mask"]) {
  if (mask === undefined) return Effect.succeed(null);
  if (mask.width !== frame.width || mask.height !== frame.height) {
    return Effect.fail({ reason: "Annotation mask dimensions do not match the ROI frame." });
  }
  if (mask.format === "png") {
    return Effect.tryPromise({
      try: () => decodeMaskPng(mask.bytes, mask.width, mask.height),
      catch: () => ({ reason: "Could not decode the annotation mask." }),
    });
  }
  if (
    (mask.format !== undefined && mask.format !== "raw") ||
    !isMask(mask.bytes) ||
    mask.bytes.length !== frame.width * frame.height
  ) {
    return Effect.fail({ reason: "Annotation mask pixels are invalid." });
  }
  return Effect.succeed(mask.bytes);
}

const currentAnnotation = (model: AnnotateModel) => ({
  classificationLabelId: model.classificationLabelId,
  mask: model.mask,
});

const comparisonPageFor = (scan: RoiWorkspaceScan, model: AnnotateModel) => {
  const page = annotationComparisonPage(scan, model, model.comparisonColumns, model.comparisonPage);
  return { ...page, key: `${model.comparisonRevision}:${page.key}` };
};

const currentComparisonTiles = (model: AnnotateModel, key: string) =>
  model.comparisonResult?.key === key
    ? (model.comparisonResult.tiles as readonly AnnotationComparisonTile[])
    : undefined;

const closeComparison = { comparing: false, comparisonResult: null };

// A frame reload starts with disk state, never with masks or undo history from a prior visit.
const unloadedAnnotation = () => ({
  frame: null,
  frameError: null,
  classificationLabelId: null,
  mask: emptyMask(null),
  saved: { classificationLabelId: null, mask: emptyMask(null) },
  history: [],
  future: [],
  smartPrompts: [],
  smartLoading: false,
  lastMaskSource: "none",
  dirty: false,
  annotationDirty: false,
  pending: null,
  submitted: null,
});

const chooseFrame = (
  model: AnnotateModel,
  frame: typeof AnnotationSelectionSchema.Type,
  openEditor = false,
) => ({
  ...frame,
  ...(openEditor ? closeComparison : {}),
  comparisonPage: frame.pos === model.pos && frame.roi === model.roi ? model.comparisonPage : null,
  ...unloadedAnnotation(),
  contrast: contrastForFrameChange(
    model.contrast,
    model.contrastLocked,
    frameDisplay(model.frame as LoadedFrame | null),
  ),
  notice: "Loading ROI frame…",
});

export const AnnotateWorkspaceNoDeps = Html.component({
  name: "AnnotateWorkspace",
  props: Schema.Struct({
    workspacePath: Schema.String,
    scan: Schema.Unknown,
    labels: Schema.Array(Schema.Unknown),
    initialPos: Schema.optional(Schema.Number),
    initialRoi: Schema.optional(Schema.Number),
    measuredFrame: Schema.optional(MeasuredFrameSchema),
  }),
  model: AnnotateModelSchema,
  message: AnnotateMessage,
  restore: (model) => ({
    ...model,
    ...unloadedAnnotation(),
    comparisonResult: null,
    savingLabels: false,
    startingAnalysis: false,
    leaveApproved: false,
    notice: "Loading ROI frame…",
  }),
  reads: { expertMode: { owner: ProductExpertMode, optional: true } },
}).make({
  init: ($) => {
    const scan = $.props.scan as RoiWorkspaceScan;
    const matchedPos =
      $.props.initialPos === undefined
        ? undefined
        : scan.positions.find((position) => position.pos === $.props.initialPos);
    const first = matchedPos ?? scan.positions[0];
    const matchedRoi =
      $.props.initialRoi === undefined
        ? undefined
        : first?.rois.find((box) => box.roi === $.props.initialRoi);
    const firstRoi = matchedRoi ?? first?.rois[0];
    const labels = $.props.labels as AnnotationLabel[];
    return {
      pos: first?.pos ?? 0,
      roi: firstRoi?.roi ?? 0,
      channel: $.props.measuredFrame?.channel ?? first?.channels[0] ?? 0,
      time: $.props.measuredFrame?.time ?? first?.times[0] ?? 0,
      z: $.props.measuredFrame?.z ?? first?.zSlices[0] ?? 0,
      ...unloadedAnnotation(),
      labels,
      activeLabelId: labels[0]?.id ?? null,
      mode: "classification" as const,
      tool: "brush",
      brushSize: 4,
      opacity: 0.35,
      contrast: null,
      contrastLocked: false,
      comparing: false,
      comparisonColumns: 5,
      comparisonPage: null,
      comparisonRevision: 0,
      comparisonResult: null,
      startingAnalysis: false,
      labelDialogOpen: false,
      labelError: null,
      savingLabels: false,
      leaveApproved: false,
      notice:
        labels.length === 0 ? "Create a label to classify or segment ROIs." : "Loading ROI frame…",
    };
  },
  update: {
    SelectionChanged: ($, { pos, roi, channel, time, z, openEditor = false }) => {
      if ($.model.submitted !== null || $.model.smartLoading || $.model.startingAnalysis)
        return $.model;
      const current = $.model;
      if (
        pos === current.pos &&
        roi === current.roi &&
        channel === current.channel &&
        time === current.time &&
        z === current.z
      )
        return openEditor ? $.evolve(closeComparison) : current;
      const frame = { pos, roi, channel, time, z };
      return current.annotationDirty
        ? $.evolve({ pending: { kind: "frame" as const, frame, openEditor } })
        : $.evolve(chooseFrame(current, frame, openEditor));
    },
    ComparisonToggled: ($, { pressed }) =>
      pressed ? $.evolve({ comparing: true }) : $.evolve(closeComparison),
    ComparisonSizeChanged: ($, { columns }) =>
      $.evolve({ comparisonColumns: columns, comparisonPage: null }),
    ComparisonPageChanged: ($, { page }) => $.evolve({ comparisonPage: page }),
    ComparisonLoaded: ($, { key, tiles }) =>
      $.model.comparing && key === comparisonPageFor($.props.scan as RoiWorkspaceScan, $.model).key
        ? $.evolve({ comparisonResult: { key, tiles } })
        : $.model,
    RequestedAnalysis: ($) => {
      if (annotationBusy($.model)) return $.model;
      if ($.model.annotationDirty) return $.evolve({ pending: { kind: "analyze" as const } });
      return $.evolve({ startingAnalysis: true, notice: "Starting analysis…" }).run(
        StartAnalysis.make({ workspacePath: $.props.workspacePath }),
      );
    },
    SucceededStartAnalysis: ($) =>
      $.evolve({ startingAnalysis: false, leaveApproved: true, notice: "" }).run(
        Router.push(
          FullstackRoute,
          FullstackRoute.Analysis({ search: { workspace: $.props.workspacePath } }),
        ).pipe(Command.map(() => AnnotateMessage.LeaveFinished())),
      ),
    FailedStartAnalysis: ($, { reason }) => $.evolve({ startingAnalysis: false, notice: reason }),
    PageRequested: ($, { route }) =>
      $.model.startingAnalysis
        ? $.model
        : $.model.annotationDirty || $.model.submitted !== null || $.model.smartLoading
          ? $.evolve({ pending: { kind: "page" as const, route } })
          : $.run(Router.push(FullstackRoute, route).pipe(Command.asNoop)),
    NavigationCancelled: ($) => $.evolve({ pending: null }),
    LeaveWithoutSaving: ($) => {
      const pending = $.model.pending;
      if (pending === null || $.model.submitted !== null || $.model.smartLoading) return $.model;
      if (pending.kind === "analyze") {
        return $.evolve({
          startingAnalysis: true,
          pending: null,
          notice: "Starting analysis…",
        }).run(StartAnalysis.make({ workspacePath: $.props.workspacePath }));
      }
      return pending.kind === "frame"
        ? $.evolve(chooseFrame($.model, pending.frame, pending.openEditor))
        : $.evolve({ pending: null, leaveApproved: true }).run(
            Router.push(FullstackRoute, pending.route).pipe(
              Command.map(() => AnnotateMessage.LeaveFinished()),
            ),
          );
    },
    LeaveFinished: ($) => $.evolve({ leaveApproved: false }),
    FrameLoaded: ($, { frame }) => {
      const typed = frame as LoadedFrame;
      return $.evolve({
        frame: typed,
        frameError: null,
        mask: emptyMask(typed),
        notice: "ROI frame loaded.",
      });
    },
    AnnotationLoaded: ($, { annotation, mask }) => {
      const loadedMask = isMask(mask) ? mask : $.model.mask;
      const typed = annotation as { readonly classificationLabelId?: string | null };
      const classificationLabelId = typed.classificationLabelId ?? null;
      return $.evolve({
        mask: loadedMask,
        classificationLabelId,
        activeLabelId: classificationLabelId ?? $.model.activeLabelId,
        saved: { classificationLabelId, mask: loadedMask },
        dirty: false,
        annotationDirty: false,
        notice: "Annotation loaded.",
      });
    },
    LoadFailed: ($, { reason }) => $.evolve({ frame: null, frameError: reason, notice: reason }),
    MaskCommitted: ($, { mask }) => {
      if (!isMask(mask)) return $.model;
      return $.evolve({
        mask,
        history: [...$.model.history, currentAnnotation($.model)].slice(-20),
        future: [],
        dirty: true,
        annotationDirty: true,
        notice: "Mask edited.",
      });
    },
    AnnotationCommitted: ($, { classificationLabelId, mask }) =>
      !isMask(mask)
        ? $.model
        : $.evolve({
            classificationLabelId,
            mask,
            history: [...$.model.history, currentAnnotation($.model)].slice(-20),
            future: [],
            dirty: true,
            annotationDirty: true,
            notice: "Annotation edited.",
          }),
    Undo: ($) => {
      const history = $.model.history;
      const previous = history.at(-1);
      if (previous === undefined) return $.model;
      return $.evolve({
        ...previous,
        history: history.slice(0, -1),
        future: [...$.model.future, currentAnnotation($.model)],
        lastMaskSource: "undo",
        dirty: true,
        annotationDirty: true,
        notice: "Undo.",
      });
    },
    Redo: ($) => {
      const next = $.model.future.at(-1);
      return next === undefined
        ? $.model
        : $.evolve({
            ...next,
            future: $.model.future.slice(0, -1),
            history: [...$.model.history, currentAnnotation($.model)].slice(-20),
            dirty: true,
            annotationDirty: true,
            notice: "Redo.",
          });
    },
    Discard: ($) =>
      $.evolve({
        ...$.model.saved,
        history: [],
        future: [],
        dirty: false,
        annotationDirty: false,
        smartPrompts: [],
        notice: "Discarded unsaved annotation changes.",
      }),
    SetMode: ($, { mode }) => $.evolve({ mode }),
    SetTool: ($, { tool }) => $.evolve({ tool }),
    SetBrush: ($, { size }) => $.evolve({ brushSize: Math.max(1, Math.round(size)) }),
    SetOpacity: ($, { opacity }) => $.evolve({ opacity: Math.min(1, Math.max(0, opacity)) }),
    SetContrast: ($, { contrast, lock }) =>
      $.evolve({ contrast, contrastLocked: lock || $.model.contrastLocked }),
    SetContrastLocked: ($, { locked }) => {
      const { model } = $;
      const frame = model.comparing
        ? comparisonContrastFrame(
            currentComparisonTiles(
              model,
              comparisonPageFor($.props.scan as RoiWorkspaceScan, model).key,
            ) ?? [],
            model.contrast,
          )
        : frameDisplay(model.frame as LoadedFrame | null);
      return $.evolve({
        contrastLocked: locked,
        contrast: contrastForFrameChange(model.contrast, locked, frame),
      });
    },
    SetActiveLabel: ($, { labelId }) => $.evolve({ activeLabelId: labelId }),
    LabelDialogChanged: ($, { open }) => $.evolve({ labelDialogOpen: open, labelError: null }),
    SaveLabelsRequested: ($, { labels }) =>
      $.evolve({ savingLabels: true, labelError: null }).run(
        SaveAnnotationLabels.make({ workspacePath: $.props.workspacePath, labels }),
      ),
    LabelsSaved: ($, { labels }) => {
      const typed = labels as ReadonlyArray<AnnotationLabel>;
      return $.evolve({
        labels: typed,
        activeLabelId: typed.some((label) => label.id === $.model.activeLabelId)
          ? $.model.activeLabelId
          : (typed[0]?.id ?? null),
        savingLabels: false,
        labelDialogOpen: false,
        notice: "Labels saved.",
      });
    },
    LabelsFailed: ($, { reason }) => $.evolve({ savingLabels: false, labelError: reason }),
    SaveRequested: ($) => {
      const frame = $.model.frame as LoadedFrame | null;
      if (frame === null) return $.evolve({ notice: "No ROI frame loaded." });
      if (annotationBusy($.model)) return $.model;
      const submitted = currentAnnotation($.model);
      return $.evolve({ submitted, notice: "Saving annotation…" }).run(
        SaveRoiAnnotation.make({
          workspacePath: $.props.workspacePath,
          frame: {
            pos: $.model.pos,
            roi: $.model.roi,
            channel: $.model.channel,
            time: $.model.time,
            z: $.model.z,
          },
          classificationLabelId: submitted.classificationLabelId,
          mask: { width: frame.width, height: frame.height, bytes: submitted.mask },
        }),
      );
    },
    AnnotationSaved: ($) => {
      const { pending, submitted } = $.model;
      if (submitted === null) return $.model;
      // Edits replace the mask. Only the snapshot passed to the command was persisted.
      const changed =
        submitted.mask !== $.model.mask ||
        submitted.classificationLabelId !== $.model.classificationLabelId;
      const update = $.evolve({
        submitted: null,
        dirty: changed,
        annotationDirty: changed,
        saved: submitted,
        pending: changed ? pending : null,
        comparisonRevision: $.model.comparisonRevision + 1,
        notice: changed
          ? "Saved the submitted annotation. Current edits remain unsaved."
          : "Annotation saved.",
      });
      if (pending === null || changed) return update;
      if (pending.kind === "analyze") {
        return update
          .evolve({ startingAnalysis: true, notice: "Starting analysis…" })
          .run(StartAnalysis.make({ workspacePath: $.props.workspacePath }));
      }
      return pending.kind === "frame"
        ? update.evolve(chooseFrame($.model, pending.frame, pending.openEditor))
        : update.run(Router.push(FullstackRoute, pending.route).pipe(Command.asNoop));
    },
    AnnotationFailed: ($, { reason }) => $.evolve({ submitted: null, notice: reason }),
    SmartPromptClicked: ($, { x, y, negative }) => {
      const frame = $.model.frame as LoadedFrame | null;
      if (frame === null || annotationBusy($.model)) return $.model;
      const prompts: SmartSegmentPoint[] = [
        ...($.model.smartPrompts as ReadonlyArray<SmartSegmentPoint>),
        { x, y, label: negative ? 0 : 1 },
      ];
      return $.evolve({
        smartPrompts: prompts,
        smartLoading: true,
        notice: `Smart segment running with ${prompts.length} prompt(s)…`,
      }).run(
        SmartSegment.make({
          workspacePath: $.props.workspacePath,
          frame: {
            pos: $.model.pos,
            roi: $.model.roi,
            channel: $.model.channel,
            time: $.model.time,
            z: $.model.z,
          },
          points: prompts,
        }),
      );
    },
    SmartPromptCleared: ($) =>
      $.evolve({ smartPrompts: [], smartLoading: false, notice: "Smart prompts cleared." }),
    SmartSegmentReady: ($, { width, height, mask }) => {
      const frame = $.model.frame as LoadedFrame | null;
      if (frame === null) return $.model;
      if (width !== frame.width || height !== frame.height) {
        return $.evolve({
          smartLoading: false,
          notice: `Smart mask dimensions ${width}×${height} do not match the ROI ${frame.width}×${frame.height}.`,
        });
      }
      if (!(mask instanceof Uint8Array)) {
        return $.evolve({ smartLoading: false, notice: "Smart mask pixels are invalid." });
      }
      const committed = commitSmartMask({
        currentMask: $.model.mask,
        history: $.model.history.map((snapshot) => snapshot.mask),
        labels: $.model.labels as ReadonlyArray<AnnotationLabel>,
        activeLabelId: $.model.activeLabelId,
        width,
        height,
        binary: mask,
      });
      if (!committed.ok) {
        return $.evolve({ smartLoading: false, notice: committed.notice });
      }
      return $.evolve({
        mask: committed.mask,
        history: [...$.model.history, currentAnnotation($.model)].slice(-20),
        future: [],
        smartLoading: false,
        lastMaskSource: "smart",
        dirty: true,
        annotationDirty: true,
        notice: "Smart segment mask applied.",
      });
    },
    SmartSegmentFailed: ($, { reason }) =>
      $.evolve({ smartLoading: false, notice: `Smart segment failed: ${reason}` }),
    Notice: ($, { text }) => $.evolve({ notice: text }),
  },
  subscriptions: ($) => [
    annotationShortcuts($.props.scan as RoiWorkspaceScan, $.model),
    ...($.model.annotationDirty && !$.model.leaveApproved ? guardUnsavedEdits("annotation") : []),
    subscribeAnnotationComparison(
      $.props.workspacePath,
      $.model.comparing ? comparisonPageFor($.props.scan as RoiWorkspaceScan, $.model) : null,
    ),
    Subscription.make(
      "annotate-frame",
      [
        $.props.workspacePath,
        $.model.pos,
        $.model.roi,
        $.model.channel,
        $.model.time,
        $.model.z,
      ] as const,
      ([workspacePath, pos, roi, channel, time, z]) =>
        Stream.fromEffect(
          Effect.gen(function* () {
            const api = yield* FullstackApi;
            // A synchronous frame source must not replace the editor during hydration.
            yield* Effect.yieldNow;
            const frame = { pos, roi, channel, time, z };
            const loadedFrame = yield* api.loadRoiFrame(workspacePath, frame);
            const loadedAnnotation = yield* api.loadRoiAnnotation(workspacePath, frame);
            const rawMask = yield* loadAnnotationMask(loadedFrame, loadedAnnotation.mask);
            return [
              AnnotateMessage.FrameLoaded({ frame: loadedFrame }),
              AnnotateMessage.AnnotationLoaded({
                annotation: loadedAnnotation.annotation,
                mask: rawMask,
              }),
            ];
          }),
        ).pipe(
          Stream.flatMap((messages) => Stream.fromIterable(messages)),
          Stream.catch((error) =>
            Stream.make(AnnotateMessage.LoadFailed({ reason: error.reason })),
          ),
        ),
    ),
  ],
  view: (h, model) => {
    const scan = h.props.scan as RoiWorkspaceScan;
    const position = scan.positions.find((entry) => entry.pos === model.pos);
    const roi = position?.rois.find((entry) => entry.roi === model.roi);
    const frame = frameDisplay(model.frame as LoadedFrame | null, model.contrast);
    const comparison = model.comparing ? comparisonPageFor(scan, model) : null;
    const tiles = comparison === null ? undefined : currentComparisonTiles(model, comparison.key);
    const contrastFrame =
      comparison === null ? frame : comparisonContrastFrame(tiles ?? [], model.contrast);
    const mask = model.mask;
    const labels = model.labels as ReadonlyArray<AnnotationLabel>;
    const busy = annotationBusy(model);
    const segmentation = model.mode === "segmentation";
    const expert = h.reads.expertMode?.enabled ?? false;
    const controlScan = {
      positions: scan.positions.map((entry) => ({
        pos: entry.pos,
        channels: [...entry.channels],
        times: [...entry.times],
        zSlices: [...entry.zSlices],
        rois: entry.rois.map((box) => ({ roi: box.roi, fileName: box.fileName, bbox: box })),
      })),
    };
    const controlPosition = controlScan.positions.find((entry) => entry.pos === model.pos);
    const { selectFrame, previous, next } = annotationNavigation(scan, model);
    const transientNotice = [
      "Loading ROI frame…",
      "ROI frame loaded.",
      "Annotation loaded.",
    ].includes(model.notice)
      ? undefined
      : model.notice;

    return h.div.class("contents").children(
      ProductShell(h, {
        active: "annotate",
        workspacePath: h.props.workspacePath,
        showExpert: true,
        onNavigate: (route) => AnnotateMessage.PageRequested({ route }),
        main: ViewportCard(h, {
          children: [
            AnnotationComparisonToolbar(h, {
              disabled: model.submitted !== null || model.smartLoading,
              columns: model.comparisonColumns,
              page:
                comparison === null
                  ? null
                  : {
                      first: comparison.start + 1,
                      last: comparison.start + comparison.frames.length,
                      total: comparison.total,
                      previous:
                        comparison.page > 0
                          ? AnnotateMessage.ComparisonPageChanged({ page: comparison.page - 1 })
                          : undefined,
                      next:
                        comparison.page < comparison.lastPage
                          ? AnnotateMessage.ComparisonPageChanged({ page: comparison.page + 1 })
                          : undefined,
                    },
              onToggle: (pressed) => AnnotateMessage.ComparisonToggled({ pressed }),
              onSizeChange: (columns) => AnnotateMessage.ComparisonSizeChanged({ columns }),
            }),
            StageCanvas(h, {
              captionLeft:
                comparison !== null
                  ? `Frame ${model.time} · Channel ${model.channel}`
                  : roi === undefined
                    ? "No ROI selected"
                    : `ROI ${roi.roi} · Channel ${model.channel}`,
              captionRight:
                comparison !== null
                  ? `Z ${model.z}`
                  : roi === undefined
                    ? "No frame"
                    : `${roi.w} × ${roi.h} px`,
              notice: h.div.class("contents").children(
                h.span
                  .class("sr-only")
                  .attr("data-testid", "annotate-status")
                  .children(model.notice),
                transientNotice === undefined
                  ? undefined
                  : CanvasToastStack(h, {
                      messages: [{ text: transientNotice }],
                    }),
              ),
              children:
                comparison !== null
                  ? AnnotationComparisonGrid(h, {
                      columns: model.comparisonColumns,
                      contrast: model.contrast ?? deriveAutoContrast(contrastFrame),
                      cells: comparison.frames.map((index, i) => {
                        const tile = tiles?.[i];
                        const label = labels.find(({ id }) => id === tile?.labelId);
                        return {
                          pos: index.pos,
                          roi: index.roi,
                          selected: index.pos === model.pos && index.roi === model.roi,
                          loading: tile === undefined,
                          frame: tile?.frame ?? null,
                          label,
                          labelText:
                            tile === undefined
                              ? "Loading label…"
                              : tile.labelUnavailable
                                ? "Label unavailable"
                                : (label?.name ?? tile.labelId ?? "Unlabeled"),
                          open: AnnotateMessage.SelectionChanged({ ...index, openEditor: true }),
                        };
                      }),
                    })
                  : model.frameError !== null
                    ? StageMessage(h, {
                        ...(isMissingData(model.frameError)
                          ? missingData
                          : {
                              title: "Could not load ROIs",
                              detail: model.frameError,
                              action: "Align" as const,
                            }),
                        workspacePath: h.props.workspacePath,
                      })
                    : AnnotationCanvas(h, {
                        key: "annotation-canvas",
                        class: "h-full w-full",
                        frame,
                        labels,
                        mask,
                        activeLabelId: model.activeLabelId,
                        tool: model.tool,
                        brushSize: model.brushSize,
                        overlayOpacity: model.opacity,
                        disabled: busy || !segmentation,
                        emptyText: "Loading ROI frame…",
                        smartSegmentPrompts: (
                          model.smartPrompts as readonly SmartSegmentPoint[]
                        ).map((point) => ({
                          x: point.x,
                          y: point.y,
                          label: point.label === 0 ? 0 : 1,
                        })),
                        onMaskCommit: (next) => AnnotateMessage.MaskCommitted({ mask: next }),
                        onSmartSegmentClick: ({ x, y, negative }) =>
                          AnnotateMessage.SmartPromptClicked({ x, y, negative }),
                        onSmartEraseClick: ({ x, y }) =>
                          AnnotateMessage.SmartPromptClicked({ x, y, negative: true }),
                      }),
            }),
          ],
        }),
        right: [
          RoiFrameNavigation(h, {
            key: "annotate-navigation",
            standard: !expert,
            position: controlPosition,
            scan: controlScan,
            sectionAppearance: "rail",
            selection: {
              pos: model.pos,
              roi: model.roi,
              channel: model.channel,
              timeIndex: selectedIndex(position?.times, model.time),
              zIndex: selectedIndex(position?.zSlices, model.z),
            },
            onSelectionChange: selectFrame,
          }),
          ContrastControl(h, {
            key: "annotate-contrast",
            ariaLabel: "Contrast",
            contrast: model.contrast,
            contrastLocked: model.contrastLocked,
            disabled: contrastFrame === null,
            frame: contrastFrame,
            role: "region",
            sectionAppearance: "rail",
            onContrastChange: (contrast, options) =>
              AnnotateMessage.SetContrast({ contrast, lock: options?.lock ?? false }),
            onContrastLockedChange: (locked) => AnnotateMessage.SetContrastLocked({ locked }),
          }),
          !model.comparing &&
            h.div.class("contents").children(
              AnnotationControlRail<AnnotateMessageType>(h, {
                key: "annotate-controls",
                insertAfterMode: segmentation
                  ? PanelSection(h, {
                      key: "annotate-tool",
                      appearance: "rail",
                      title: "Tool",
                      children: AnnotationToolGrid(h, {
                        key: "annotation-tools",
                        layout: "rail",
                        canEditTools: !busy,
                        shortcutsEnabled: !busy,
                        toolActions: buildAnnotationToolActions(model.tool, () => {}, busy, {
                          viewable: frame !== null,
                        }),
                        onSelectTool: (tool) => AnnotateMessage.SetTool({ tool }),
                      }),
                    })
                  : undefined,
                activeLabelId: model.activeLabelId,
                annotation: {
                  current: { classificationLabelId: model.classificationLabelId, mask },
                  dirty: model.annotationDirty && !busy,
                  canUndo: model.history.length > 0 && !busy,
                  canRedo: model.future.length > 0 && !busy,
                  undo: AnnotateMessage.Undo(),
                  redo: AnnotateMessage.Redo(),
                  discard: AnnotateMessage.Discard(),
                  commit: (annotation) => AnnotateMessage.AnnotationCommitted(annotation),
                },
                brushSize: model.brushSize,
                canEdit: !busy,
                frame,
                labels,
                mode: model.mode,
                openLabelDialog: AnnotateMessage.LabelDialogChanged({ open: true }),
                overlayOpacity: model.opacity,
                sectionAppearance: "rail",
                setActiveLabelId: (labelId) => AnnotateMessage.SetActiveLabel({ labelId }),
                setBrushSize: (size) => AnnotateMessage.SetBrush({ size }),
                setMode: (mode) => AnnotateMessage.SetMode({ mode }),
                setOverlayOpacity: (opacity) => AnnotateMessage.SetOpacity({ opacity }),
                workspacePath: h.props.workspacePath,
              }),
            ),
          !model.comparing &&
            PanelSection(h, {
              key: "annotate-actions",
              appearance: "rail",
              title: "Action",
              children: RailControlStack(h).children(
                Button(h, {
                  ariaLabel: "Save annotation",
                  class: "w-full justify-center",
                  disabled: busy || !model.annotationDirty,
                  size: "sm",
                  variant: "outline",
                  onPress: AnnotateMessage.SaveRequested(),
                }).children("Save"),
                Button(h, {
                  class: "w-full justify-center",
                  size: "sm",
                  variant: "outline",
                  disabled: busy || previous === undefined,
                  onPress: previous === undefined ? undefined : selectFrame(previous),
                }).children("Back"),
                Button(h, {
                  class: "w-full justify-center",
                  size: "sm",
                  variant: "outline",
                  disabled: busy || next === undefined,
                  onPress: next === undefined ? undefined : selectFrame(next),
                }).children("Next"),
                Button(h, {
                  class: "w-full justify-center",
                  size: "sm",
                  disabled: busy,
                  onPress: AnnotateMessage.RequestedAnalysis(),
                }).children(model.startingAnalysis ? "Starting…" : "Analyze"),
              ),
            }),
        ],
      }),
      LabelCreationDialog<AnnotateMessageType>(h, {
        key: "annotation-label-dialog",
        open: model.labelDialogOpen,
        labels,
        error: model.labelError,
        saving: model.savingLabels,
        workspacePath: h.props.workspacePath,
        onOpenChange: (open) => AnnotateMessage.LabelDialogChanged({ open }),
        onSave: (labels) => AnnotateMessage.SaveLabelsRequested({ labels }),
      }),
      model.pending === null
        ? undefined
        : ModalScrim<AnnotateMessageType>(h, {
            key: "annotate-unsaved",
            ariaLabel: "Unsaved annotation changes",
            onDismiss: () => AnnotateMessage.NavigationCancelled(),
            children: [
              h.h2.class("text-lg font-semibold").children("Unsaved annotation changes"),
              h.p
                .class("text-muted-foreground")
                .children("Save the current annotation before continuing?"),
              h.div.class("flex justify-end gap-2").children(
                Button(h, {
                  size: "sm",
                  variant: "ghost",
                  onPress: AnnotateMessage.NavigationCancelled(),
                }).children("Cancel"),
                Button(h, {
                  size: "sm",
                  variant: "outline",
                  disabled: busy,
                  onPress: AnnotateMessage.LeaveWithoutSaving(),
                }).children("Skip Save"),
                Button(h, {
                  size: "sm",
                  disabled: busy,
                  onPress: AnnotateMessage.SaveRequested(),
                }).children("Save"),
              ),
            ],
          }),
    );
  },
});
export const AnnotateWorkspace = AnnotateWorkspaceNoDeps.pipe(
  Component.provide([
    SaveAnnotationLabels.layer,
    SaveRoiAnnotation.layer,
    SmartSegment.layer,
    StartAnalysis.layer,
  ]),
);

function AnnotateStatus<M>(h: Html.H<M>, workspacePath: string, message: StageMessageOptions) {
  return ProductShell(h, {
    active: "annotate",
    workspacePath,
    showExpert: true,
    contentClass: "h-full items-center justify-center",
    right: IdleAnnotateRailHostView(h),
    children: StageMessage(h, { ...message, workspacePath }),
  });
}

export function UnavailableCrop<M>(h: Html.H<M>, workspacePath: string) {
  return AnnotateStatus(h, workspacePath, {
    title: "Requested crop unavailable",
    detail: "Check the Position and ROI in Analysis, or open Annotate to choose a current crop.",
    action: "Annotate",
  });
}

const AnnotateSessionNoDeps = Html.component({
  name: "AnnotateSession",
  props: Schema.Struct({
    workspacePath: Schema.String,
    initialPos: Schema.optional(Schema.Number),
    initialRoi: Schema.optional(Schema.Number),
    measuredFrame: Schema.optional(MeasuredFrameSchema),
  }),
  model: Schema.Struct({}),
  message: Schema.Never,
  restore: false,
  queries: {
    scan: {
      query: ReadRoiWorkspace,
      args: ({ props }) =>
        props.measuredFrame ? undefined : { workspacePath: props.workspacePath },
    },
    measured: {
      query: ReadMeasuredScan,
      args: ({ props }) =>
        props.measuredFrame
          ? { workspacePath: props.workspacePath, frame: props.measuredFrame }
          : undefined,
    },
    labels: {
      query: ReadAnnotationLabels,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) => {
    const placeholder = (message: StageMessageOptions) =>
      AnnotateStatus(h, h.props.workspacePath, message);
    const currentScan = h.props.measuredFrame ? h.queries.measured : h.queries.scan;
    if (AsyncResult.isSuccess(currentScan) && !currentScan.value)
      return UnavailableCrop(h, h.props.workspacePath);
    const scan = AsyncResult.match(currentScan, {
      onInitial: () => ({ value: null as RoiWorkspaceScan | null, error: null as string | null }),
      onFailure: (failure) => ({
        value: null,
        error: Option.match(AsyncResult.error(failure), {
          onNone: () => "The ROI workspace could not be read.",
          onSome: (error) => error.reason,
        }),
      }),
      onSuccess: ({ value }) => ({ value: value as RoiWorkspaceScan, error: null }),
    });
    const labels = AsyncResult.match(h.queries.labels, {
      onInitial: () => [] as ReadonlyArray<AnnotationLabel>,
      onFailure: () => [] as ReadonlyArray<AnnotationLabel>,
      onSuccess: ({ value }) => value as ReadonlyArray<AnnotationLabel>,
    });
    if (scan.error !== null) {
      return placeholder(
        isMissingData(scan.error)
          ? missingData
          : { title: "Could not load ROIs", detail: scan.error, action: "Align" },
      );
    }
    if (scan.value === null) {
      return placeholder({ title: "Scanning ROI workspace…" });
    }
    if (!scan.value.positions.some((pos) => pos.rois.length > 0)) {
      return placeholder({
        title: "No cropped ROIs",
        detail: "Align the grid and crop ROI images first. Annotation needs those ROI stacks.",
        action: "Align",
      });
    }
    const { initialPos, initialRoi } = h.props;
    if (initialPos !== undefined || initialRoi !== undefined) {
      const matches = scan.value.positions.filter((position) => position.pos === initialPos);
      const rois = matches[0]?.rois ?? [];
      if (
        matches.length !== 1 ||
        !rois.length ||
        (initialRoi !== undefined && rois.filter((box) => box.roi === initialRoi).length !== 1)
      )
        return UnavailableCrop(h, h.props.workspacePath);
    }
    return AnnotateWorkspace(h, {
      key: `annotate-workspace-${h.props.workspacePath}-${labels.map((label) => label.id).join(",")}`,
      props: {
        ...h.props,
        scan: {
          ...scan.value,
          positions: scan.value.positions.filter((pos) => pos.rois.length > 0),
        },
        labels,
      },
    });
  },
});

export const AnnotateSession = AnnotateSessionNoDeps.pipe(
  Component.provide([ReadRoiWorkspace.layer, ReadMeasuredScan.layer, ReadAnnotationLabels.layer]),
);

export const AnnotatePageNoDeps = Html.component({
  name: "AnnotatePage",
  props: Schema.Struct({
    workspacePath: Schema.String,
    initialPos: Schema.optional(Schema.Number),
    initialRoi: Schema.optional(Schema.Number),
    measuredFrame: Schema.optional(MeasuredFrameSchema),
  }),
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
  view: (h) => {
    const placeholder = (message: StageMessageOptions) =>
      AnnotateStatus(h, h.props.workspacePath, message);
    return AsyncResult.match(h.queries.assay, {
      onInitial: () => placeholder({ title: "Reading assay.json…" }),
      onFailure: (failure) => {
        const detail = Option.match(AsyncResult.error(failure), {
          onNone: () => "assay.json could not be read.",
          onSome: (error) => error.reason,
        });
        return placeholder(
          isMissingData(detail)
            ? missingData
            : { title: "Could not load assay", detail, action: "Metadata" },
        );
      },
      onSuccess: ({ value }) =>
        !value.valid || !value.json.trim()
          ? placeholder(noAssay("annotate"))
          : h.props.measuredFrame && value.summary?.type !== "transfection"
            ? UnavailableCrop(h, h.props.workspacePath)
            : AnnotateSession(h, {
                key: "annotate-session-" + JSON.stringify(h.props),
                props: h.props,
              }),
    });
  },
});

export const AnnotatePage = AnnotatePageNoDeps.pipe(Component.provide(ReadAssayDocument.layer));

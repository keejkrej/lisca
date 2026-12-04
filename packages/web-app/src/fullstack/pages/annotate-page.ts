import { Component, Subscription } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Button } from "@lisca/ui/button";
import { Field, FieldLabel } from "@lisca/ui/field";
import { Input } from "@lisca/ui/input";
import { Effect, Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import { AnnotateMessage, type AnnotateMessage as AnnotateMessageType } from "../annotate-messages";
import { SaveAnnotationLabels, SaveRoiAnnotation, SmartSegment } from "../annotate-commands";
import { ReadAnnotationLabels, ReadRoiWorkspace } from "../annotate-queries";
import { FullstackApi } from "../api";
import { ProductShell } from "../components/product-shell";
import { AnnotationCanvas } from "../instrument";
import { decodeMaskPng } from "../mask-png";
import { ReadAssayDocument, ReadWorkspaceOverview } from "../queries";
import { commitSmartMask } from "../smart-mask";
import {
  AnnotateUnavailable,
  NativeUnavailable,
  type AnnotationLabel,
  type AssayDocument,
  type LoadedFrame,
  type RoiPosition,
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
  labels: Schema.Array(Schema.Unknown),
  activeLabelId: Schema.NullOr(Schema.String),
  tool: Schema.String,
  brushSize: Schema.Number,
  opacity: Schema.Number,
  mask: Schema.Unknown,
  history: Schema.Array(Schema.Unknown),
  dirty: Schema.Boolean,
  annotationDirty: Schema.Boolean,
  labelNameDraft: Schema.String,
  smartPrompts: Schema.Array(Schema.Unknown),
  smartLoading: Schema.Boolean,
  lastMaskSource: Schema.String,
  notice: Schema.String,
});

const frameDisplay = (frame: LoadedFrame | null) =>
  frame === null
    ? null
    : {
        width: frame.width,
        height: frame.height,
        pixels: frame.pixels,
        pixelType: "uint16" as const,
        contrastDomain: { min: frame.contrastMin, max: frame.contrastMax },
        suggestedContrast: { min: frame.contrastMin, max: frame.contrastMax },
      };

const emptyMask = (frame: LoadedFrame | null): Uint8Array =>
  new Uint8Array(frame === null ? 0 : frame.width * frame.height);

const isMask = (value: unknown): value is Uint8Array => value instanceof Uint8Array;

const frameKey = (model: {
  readonly pos: number;
  readonly roi: number;
  readonly channel: number;
  readonly time: number;
  readonly z: number;
}) => `${model.pos}:${model.roi}:${model.channel}:${model.time}:${model.z}`;

export const AnnotateWorkspaceNoDeps = Html.component({
  name: "AnnotateWorkspace",
  props: Schema.Struct({
    workspacePath: Schema.String,
    scan: Schema.Unknown,
    labels: Schema.Array(Schema.Unknown),
  }),
  model: AnnotateModelSchema,
  message: AnnotateMessage,
}).make({
  init: ($) => {
    const scan = $.props.scan as RoiWorkspaceScan;
    const first = scan.positions[0];
    const firstRoi = first?.rois[0];
    const labels = $.props.labels as AnnotationLabel[];
    return {
      pos: first?.pos ?? 0,
      roi: firstRoi?.roi ?? 0,
      channel: first?.channels[0] ?? 0,
      time: first?.times[0] ?? 0,
      z: first?.zSlices[0] ?? 0,
      frame: null,
      labels,
      activeLabelId: labels[0]?.id ?? null,
      tool: "brush",
      brushSize: 12,
      opacity: 0.45,
      mask: emptyMask(null),
      history: [],
      dirty: false,
      annotationDirty: false,
      labelNameDraft: "",
      smartPrompts: [],
      smartLoading: false,
      lastMaskSource: "none",
      notice: labels.length === 0 ? "Create a label before painting." : "Loading ROI frame…",
    };
  },
  update: {
    SelectionChanged: ($, { pos, roi, channel, time, z }) =>
      $.evolve({
        pos,
        roi,
        channel,
        time,
        z,
        frame: null,
        mask: emptyMask(null),
        history: [],
        smartPrompts: [],
        smartLoading: false,
        lastMaskSource: "none",
        dirty: false,
        annotationDirty: false,
        notice: "Loading ROI frame…",
      }),
    FrameLoaded: ($, { frame }) => {
      const typed = frame as LoadedFrame;
      const current = $.model.mask;
      const mask =
        isMask(current) && current.length === typed.width * typed.height
          ? current
          : emptyMask(typed);
      return $.evolve({ frame: typed, mask, notice: "ROI frame loaded." });
    },
    AnnotationLoaded: ($, { annotation, mask }) => {
      const loadedMask = isMask(mask) ? mask : ($.model.mask as Uint8Array);
      const typed = annotation as { readonly classificationLabelId?: string | null };
      return $.evolve({
        mask: loadedMask,
        activeLabelId: typed.classificationLabelId ?? $.model.activeLabelId,
        dirty: false,
        annotationDirty: false,
        notice: "Annotation loaded.",
      });
    },
    LoadFailed: ($, { reason }) => $.evolve({ notice: reason }),
    MaskCommitted: ($, { mask }) => {
      if (!isMask(mask)) return $.model;
      const current = $.model.mask as Uint8Array;
      const history = [...($.model.history as ReadonlyArray<Uint8Array>), current].slice(-20);
      return $.evolve({
        mask,
        history,
        dirty: true,
        annotationDirty: true,
        notice: "Mask edited.",
      });
    },
    Undo: ($) => {
      const history = $.model.history as ReadonlyArray<Uint8Array>;
      const previous = history.at(-1);
      if (previous === undefined) return $.model;
      return $.evolve({
        mask: previous,
        history: history.slice(0, -1),
        lastMaskSource: "undo",
        dirty: true,
        annotationDirty: true,
        notice: "Undo.",
      });
    },
    SetTool: ($, { tool }) => $.evolve({ tool }),
    SetBrush: ($, { size }) => $.evolve({ brushSize: Math.max(1, Math.round(size)) }),
    SetOpacity: ($, { opacity }) => $.evolve({ opacity: Math.min(1, Math.max(0, opacity)) }),
    SetActiveLabel: ($, { labelId }) => $.evolve({ activeLabelId: labelId, annotationDirty: true }),
    LabelNameChanged: ($, { value }) => $.evolve({ labelNameDraft: value }),
    AddLabelRequested: ($) => {
      const name = $.model.labelNameDraft.trim();
      if (name === "") return $.model;
      const id = `label-${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${$.model.labels.length}`;
      const labels = [
        ...($.model.labels as ReadonlyArray<AnnotationLabel>),
        { id, name, color: "#38bdf8" },
      ];
      return $.evolve({
        labels,
        activeLabelId: id,
        labelNameDraft: "",
        notice: "Label added.",
      }).run(SaveAnnotationLabels.make({ workspacePath: $.props.workspacePath, labels }));
    },
    DeleteLabelRequested: ($, { labelId }) => {
      const labels = ($.model.labels as ReadonlyArray<AnnotationLabel>).filter(
        (label) => label.id !== labelId,
      );
      return $.evolve({
        labels,
        activeLabelId: labels[0]?.id ?? null,
        annotationDirty: true,
        notice: "Label deleted.",
      }).run(SaveAnnotationLabels.make({ workspacePath: $.props.workspacePath, labels }));
    },
    LabelsSaved: ($, { labels }) =>
      $.evolve({ labels: labels as ReadonlyArray<AnnotationLabel>, notice: "Labels saved." }),
    LabelsFailed: ($, { reason }) => $.evolve({ notice: reason }),
    SaveRequested: ($) => {
      const frame = $.model.frame as LoadedFrame | null;
      const mask = $.model.mask as Uint8Array;
      if (frame === null || !isMask(mask)) return $.evolve({ notice: "No ROI frame loaded." });
      return $.evolve({ notice: "Saving annotation…" }).run(
        SaveRoiAnnotation.make({
          workspacePath: $.props.workspacePath,
          frame: {
            pos: $.model.pos,
            roi: $.model.roi,
            channel: $.model.channel,
            time: $.model.time,
            z: $.model.z,
          },
          classificationLabelId: $.model.activeLabelId,
          mask: { width: frame.width, height: frame.height, bytes: mask },
        }),
      );
    },
    AnnotationSaved: ($) =>
      $.evolve({ dirty: false, annotationDirty: false, notice: "Annotation saved." }),
    AnnotationFailed: ($, { reason }) => $.evolve({ notice: reason }),
    SmartPromptClicked: ($, { x, y, negative }) => {
      const frame = $.model.frame as LoadedFrame | null;
      if (frame === null) return $.model;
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
        currentMask: $.model.mask as Uint8Array,
        history: $.model.history as ReadonlyArray<Uint8Array>,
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
        history: committed.history,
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
        Stream.unwrap(
          Effect.gen(function* () {
            const api = yield* FullstackApi;
            const frame = { pos, roi, channel, time, z };
            return Stream.fromEffect(
              Effect.all([
                api.loadRoiFrame(workspacePath, frame),
                api.loadRoiAnnotation(workspacePath, frame),
              ]),
            ).pipe(
              Stream.flatMap(([loadedFrame, loadedAnnotation]) =>
                Stream.fromEffect(
                  Effect.promise(async () => {
                    const mask = loadedAnnotation.mask;
                    const rawMask =
                      mask === undefined
                        ? null
                        : mask.format === "png"
                          ? await decodeMaskPng(mask.bytes, mask.width, mask.height)
                          : mask.bytes;
                    return [
                      AnnotateMessage.FrameLoaded({ frame: loadedFrame }),
                      AnnotateMessage.AnnotationLoaded({
                        annotation: loadedAnnotation.annotation,
                        mask: rawMask,
                      }),
                    ];
                  }),
                ).pipe(Stream.flatMap((messages) => Stream.fromIterable(messages))),
              ),
              Stream.catch((error) =>
                Stream.make(AnnotateMessage.LoadFailed({ reason: error.reason })),
              ),
            );
          }),
        ),
    ),
  ],
  view: (h, model) => {
    const workspace = h.props.workspacePath;
    const scan = h.props.scan as RoiWorkspaceScan;
    const position = scan.positions.find((entry) => entry.pos === model.pos) ?? scan.positions[0];
    const roi = position?.rois.find((entry) => entry.roi === model.roi) ?? position?.rois[0];
    const frame = model.frame as LoadedFrame | null;
    const mask = model.mask as Uint8Array;
    const labels = model.labels as ReadonlyArray<AnnotationLabel>;
    const busy = frame === null;
    const select = (
      label: string,
      value: number,
      values: ReadonlyArray<number>,
      onChange: (value: number) => AnnotateMessageType,
    ) =>
      Field(h, { class: "gap-1" }).children(
        FieldLabel(h).children(label),
        h.select
          .attr("aria-label", label)
          .value(String(value))
          .on("change", ({ value: next }) => onChange(Number(next)))
          .children(
            values.map((entry) => h.option.attr("value", String(entry)).children(String(entry))),
          ),
      );

    return h.div.class("contents").children(
      h.aside
        .class("flex w-[20rem] shrink-0 flex-col gap-3 overflow-auto border-r border-border p-3")
        .children(
          h.div.class("text-xs uppercase tracking-wide text-muted-foreground").children("Annotate"),
          select(
            "Position",
            model.pos,
            scan.positions.map((entry) => entry.pos),
            (pos) => {
              const next = scan.positions.find((entry) => entry.pos === pos);
              return AnnotateMessage.SelectionChanged({
                pos,
                roi: next?.rois[0]?.roi ?? 0,
                channel: next?.channels[0] ?? 0,
                time: next?.times[0] ?? 0,
                z: next?.zSlices[0] ?? 0,
              });
            },
          ),
          select("ROI", model.roi, position?.rois.map((entry) => entry.roi) ?? [], (roiValue) =>
            AnnotateMessage.SelectionChanged({
              pos: model.pos,
              roi: roiValue,
              channel: model.channel,
              time: model.time,
              z: model.z,
            }),
          ),
          select("Channel", model.channel, position?.channels ?? [], (channel) =>
            AnnotateMessage.SelectionChanged({
              pos: model.pos,
              roi: model.roi,
              channel,
              time: model.time,
              z: model.z,
            }),
          ),
          select("Frame", model.time, position?.times ?? [], (time) =>
            AnnotateMessage.SelectionChanged({
              pos: model.pos,
              roi: model.roi,
              channel: model.channel,
              time,
              z: model.z,
            }),
          ),
          select("Z plane", model.z, position?.zSlices ?? [], (z) =>
            AnnotateMessage.SelectionChanged({
              pos: model.pos,
              roi: model.roi,
              channel: model.channel,
              time: model.time,
              z,
            }),
          ),
          Field(h, { class: "gap-1" }).children(
            FieldLabel(h).children("Label"),
            h.select
              .attr("aria-label", "Label")
              .value(model.activeLabelId ?? "")
              .on("change", ({ value }) =>
                AnnotateMessage.SetActiveLabel({ labelId: value === "" ? null : value }),
              )
              .children(
                h.option.attr("value", "").children("No label"),
                labels.map((label) => h.option.attr("value", label.id).children(label.name)),
              ),
          ),
          Field(h, { class: "gap-1" }).children(
            FieldLabel(h).children("Tool"),
            h.select
              .attr("aria-label", "Tool")
              .value(model.tool)
              .on("change", ({ value }) => AnnotateMessage.SetTool({ tool: value }))
              .children(
                h.option.attr("value", "brush").children("Brush"),
                h.option.attr("value", "eraser").children("Eraser"),
                h.option.attr("value", "smart").children("Smart segment"),
                h.option.attr("value", "smart-erase").children("Smart erase"),
              ),
          ),
          h.label.class("flex flex-col gap-1 text-xs").children(
            h.span.children(`Brush ${model.brushSize}px`),
            h.input
              .attr("type", "range")
              .attr("aria-label", "Brush size")
              .attr("min", "1")
              .attr("max", "80")
              .attr("value", String(model.brushSize))
              .on("input", ({ value }) => AnnotateMessage.SetBrush({ size: Number(value) })),
          ),
          h.label.class("flex flex-col gap-1 text-xs").children(
            h.span.children(`Opacity ${Math.round(model.opacity * 100)}%`),
            h.input
              .attr("type", "range")
              .attr("aria-label", "Overlay opacity")
              .attr("min", "0")
              .attr("max", "100")
              .attr("value", String(Math.round(model.opacity * 100)))
              .on("input", ({ value }) =>
                AnnotateMessage.SetOpacity({ opacity: Number(value) / 100 }),
              ),
          ),
          h.div.class("flex gap-2").children(
            Button(h, {
              variant: "outline",
              size: "sm",
              disabled: (model.history as ReadonlyArray<unknown>).length === 0,
              onPress: AnnotateMessage.Undo(),
            }).children("Undo"),
            Button(h, {
              variant: "default",
              size: "sm",
              disabled: busy || !model.annotationDirty,
              onPress: AnnotateMessage.SaveRequested(),
            }).children("Save annotation"),
          ),
          h.div.class("flex flex-col gap-2 rounded border border-border p-2").children(
            h.p.class("text-xs font-medium").children("Labels"),
            Input(h, {
              ariaLabel: "New label name",
              value: model.labelNameDraft,
              placeholder: "New label",
              onInput: (value) => AnnotateMessage.LabelNameChanged({ value }),
            }),
            h.div.class("flex gap-1").children(
              Button(h, {
                variant: "outline",
                size: "sm",
                disabled: model.labelNameDraft.trim() === "",
                onPress: AnnotateMessage.AddLabelRequested(),
              }).children("Add"),
              Button(h, {
                variant: "ghost",
                size: "sm",
                disabled: model.activeLabelId === null,
                onPress: AnnotateMessage.DeleteLabelRequested({
                  labelId: model.activeLabelId ?? "",
                }),
              }).children("Delete"),
            ),
          ),
          h.p
            .class("text-xs text-muted-foreground")
            .attr("data-testid", "annotate-status")
            .children(model.notice),
        ),
      h.div.class("flex min-h-0 flex-1 flex-col p-3").children(
        h.div.class("min-h-0 flex-1").children(
          AnnotationCanvas(h, {
            key: "annotation-canvas",
            frame: frameDisplay(frame),
            labels,
            mask,
            activeLabelId: model.activeLabelId,
            tool: model.tool as never,
            brushSize: model.brushSize,
            overlayOpacity: model.opacity,
            disabled: busy,
            emptyText: "Loading ROI frame…",
            smartSegmentPrompts: (model.smartPrompts as ReadonlyArray<SmartSegmentPoint>).map(
              (point) => ({ x: point.x, y: point.y, label: (point.label === 0 ? 0 : 1) as 0 | 1 }),
            ),
            onMaskCommit: (next) => AnnotateMessage.MaskCommitted({ mask: next }),
            onSmartSegmentClick: ({ x, y, negative }) =>
              AnnotateMessage.SmartPromptClicked({ x, y, negative }),
            onSmartEraseClick: ({ x, y }) =>
              AnnotateMessage.SmartPromptClicked({ x, y, negative: true }),
          }),
        ),
        h.p
          .class("text-xs text-muted-foreground")
          .children(
            roi === undefined
              ? "No ROI selected."
              : `ROI ${roi.roi} · ${roi.w}×${roi.h} · ${roi.fileName}`,
          ),
      ),
    );
  },
});

export const AnnotateWorkspace = AnnotateWorkspaceNoDeps.pipe(
  Component.provide([SaveAnnotationLabels.layer, SaveRoiAnnotation.layer, SmartSegment.layer]),
);

const AnnotateSessionNoDeps = Html.component({
  name: "AnnotateSession",
  props: Schema.Struct({ workspacePath: Schema.String }),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    scan: {
      query: ReadRoiWorkspace,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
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
    const scan = AsyncResult.match(h.queries.scan, {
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
      return h.p.class("p-4 text-sm text-destructive").children(scan.error);
    }
    if (scan.value === null) {
      return h.p.class("p-4 text-sm text-muted-foreground").children("Scanning ROI workspace…");
    }
    if (scan.value.positions.length === 0) {
      return h.p
        .class("p-4 text-sm text-destructive")
        .children("No cropped ROI Positions. Run Align and Crop first.");
    }
    return AnnotateWorkspace(h, {
      key: `annotate-workspace-${h.props.workspacePath}-${labels.map((label) => label.id).join(",")}`,
      props: { workspacePath: h.props.workspacePath, scan: scan.value, labels },
    });
  },
});

export const AnnotateSession = AnnotateSessionNoDeps.pipe(
  Component.provide([ReadRoiWorkspace.layer, ReadAnnotationLabels.layer]),
);

export const AnnotatePageNoDeps = Html.component({
  name: "AnnotatePage",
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
      onSuccess: () =>
        AnnotateSession(h, {
          key: `annotate-session-${h.props.workspacePath}`,
          props: { workspacePath: h.props.workspacePath },
        }),
    });
    return ProductShell(h, {
      active: "annotate",
      workspacePath: h.props.workspacePath,
      children: content,
    });
  },
});

export const AnnotatePage = AnnotatePageNoDeps.pipe(
  Component.provide([ReadWorkspaceOverview.layer, ReadAssayDocument.layer]),
);

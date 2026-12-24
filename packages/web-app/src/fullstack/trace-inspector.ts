import { Subscription, UiSchema } from "@effect/ui";
import { Canvas, Html } from "@effect/ui/html";
import { Button } from "@lisca/ui/button";
import { Field, FieldLabel } from "@lisca/ui/field";
import { Input } from "@lisca/ui/input";
import { Effect, Schema, Stream } from "effect";

import {
  MAX_FRAMES,
  publishedTraces,
  readTrace,
  validTraceAxes,
  type Measurement,
  type TraceFit,
  type TraceResult,
} from "./trace-inspection";
import { parseCropIndex, type AnalysisProgress, type RoiPosition } from "./types";

const format = new Intl.NumberFormat("en-US", { maximumFractionDigits: 3 });
const onset = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });
const fitLabel = (fit: TraceFit) => {
  switch (fit.status) {
    case "success":
      return "Fit succeeded. Fitted onset " + onset.format(fit.onset) + " min.";
    case "failed":
      return "Fit failed. No fitted onset.";
    case "missing":
      return "No fit published for this ROI and channel.";
    case "ambiguous":
      return "Fit unavailable. The fit table does not identify a channel.";
  }
};

const TraceMessage = UiSchema.TaggedEnum({
  SelectedChannel: { channel: Schema.Number },
  ChangedFrame: { frame: Schema.String },
  LoadedTrace: { channel: Schema.Number, result: Schema.Unknown },
  FailedTrace: { channel: Schema.Number, reason: Schema.String },
});

const selectFrame = (time: number) => TraceMessage.ChangedFrame({ frame: String(time) });

function timeCourse(
  h: Html.H<typeof TraceMessage.Type>,
  points: readonly Measurement[],
  selected: Measurement,
) {
  const values = points.map((point) => point.corrected);
  const low = Math.min(...values);
  const high = Math.max(...values);
  const first = points[0]!.time;
  const last = points[points.length - 1]!.time;
  const x = (time: number) => (last === first ? 300 : 6 + (588 * (time - first)) / (last - first));
  const y = (value: number) => (high === low ? 52 : 98 - (92 * (value - low)) / (high - low));
  const cursor = x(selected.time);
  return h.figure.class("min-w-0 flex-1").children(
    h.figcaption
      .class("flex flex-wrap justify-between gap-1 text-xs text-muted-foreground")
      .children(
        h.span.children("Corrected fluorescence (a.u.)"),
        h.span
          .class("tabular-nums")
          .children("Range " + format.format(low) + " to " + format.format(high)),
      ),
    Canvas.view(h, {
      width: 600,
      height: 104,
      pixelRatio: "auto",
      shapes: [
        Canvas.Path({
          commands: points.map((point, i) => {
            const xy = { x: x(point.time), y: y(point.corrected) };
            return i === 0 ? Canvas.PathCommand.MoveTo(xy) : Canvas.PathCommand.LineTo(xy);
          }),
          stroke: "#3b5cf6",
          lineWidth: 2,
          lineJoin: "round",
        }),
        Canvas.Path({
          commands: [
            Canvas.PathCommand.MoveTo({ x: cursor, y: 0 }),
            Canvas.PathCommand.LineTo({ x: cursor, y: 104 }),
          ],
          stroke: "#777777",
          lineWidth: 1,
        }),
        Canvas.Circle({
          x: cursor,
          y: y(selected.corrected),
          radius: 4,
          fill: "#3b5cf6",
          stroke: "#ffffff",
          lineWidth: 1.5,
        }),
      ],
      onPointerDown: ({ x: target }) =>
        selectFrame(
          points.reduce((best, p) =>
            Math.abs(x(p.time) - target) < Math.abs(x(best.time) - target) ? p : best,
          ).time,
        ),
    })
      .style({ width: "100%", height: "6.5rem" })
      .class("cursor-crosshair border-b border-border")
      .attr("role", "img")
      .attr(
        "aria-label",
        "Measured corrected fluorescence by source frame. Use the frame controls to select a value.",
      )
      .children(),
    h.div
      .class("flex justify-between text-xs tabular-nums text-muted-foreground")
      .children(
        h.span.children("Frame " + first),
        last === first ? undefined : h.span.children("Frame " + last),
      ),
  );
}

const TraceInspector = Html.component({
  name: "TraceInspector",
  props: Schema.Struct({
    workspace: Schema.String,
    run: Schema.String,
    sample: Schema.String,
    pos: Schema.Number,
    roi: Schema.Number,
    channels: Schema.Array(Schema.Struct({ channel: Schema.Number, path: Schema.String })),
    times: Schema.Array(Schema.Number),
    fit: Schema.NullOr(Schema.String),
  }),
  model: Schema.Struct({
    channel: Schema.NullOr(Schema.Number),
    frame: Schema.String,
    result: Schema.NullOr(Schema.Unknown),
    error: Schema.String,
  }),
  message: TraceMessage,
  restore: false,
}).make({
  init: ({ props }) => ({
    channel: props.channels.length === 1 ? props.channels[0]!.channel : null,
    frame: String(props.times[0]),
    result: null,
    error: "",
  }),
  update: {
    SelectedChannel: ($, { channel }) =>
      channel === $.model.channel ? $.model : $.evolve({ channel, result: null, error: "" }),
    ChangedFrame: ($, { frame }) => $.evolve({ frame }),
    LoadedTrace: ($, { channel, result }) =>
      channel === $.model.channel ? $.evolve({ result, error: "" }) : $.model,
    FailedTrace: ($, { channel, reason }) =>
      channel === $.model.channel ? $.evolve({ result: null, error: reason }) : $.model,
  },
  subscriptions: ({ props, model }) => {
    const source = props.channels.find(({ channel }) => channel === model.channel);
    if (!source) return [];
    const { channel, path } = source;
    return [
      Subscription.make("trace-by-channel", channel, () =>
        Stream.fromEffect(
          Effect.tryPromise({
            try: (signal) =>
              readTrace({ ...props, channel, path, multi: props.channels.length > 1 }, signal),
            catch: (cause) =>
              cause instanceof Error ? cause.message : "The published trace could not be read.",
          }).pipe(
            Effect.match({
              onSuccess: (result) => TraceMessage.LoadedTrace({ channel, result }),
              onFailure: (reason) => TraceMessage.FailedTrace({ channel, reason }),
            }),
          ),
        ),
      ),
    ];
  },
  view: (h, model) => {
    const { workspace, run, sample, pos, roi, times, channels } = h.props;
    const { channel, frame } = model;
    const data = model.result as TraceResult | null;
    const time = parseCropIndex(frame);
    const ordinal = time === null ? -1 : times.indexOf(time);
    const point = data?.points[ordinal];
    const value = (label: string, id: string, amount: number) =>
      h.div
        .class("min-w-0")
        .children(
          h.dt.class("text-xs text-muted-foreground").children(label),
          h.dd
            .class("text-base font-medium tabular-nums")
            .attr("data-testid", id)
            .children(format.format(amount)),
        );
    return h.section
      .class("flex flex-col gap-3 border-y border-border py-3")
      .attr("data-testid", "trace-measurement")
      .children(
        h.div.class("flex flex-wrap items-end gap-3").children(
          channels.length === 1
            ? h.span.class("self-center font-medium").children("Signal channel " + channel)
            : h.div.class("flex flex-wrap items-center gap-1 self-center").children(
                h.span.class("text-xs text-muted-foreground").children("Signal channel"),
                channels.map((option) =>
                  Button(h, {
                    size: "sm",
                    variant: channel === option.channel ? "selected" : "outline",
                    ariaLabel: "Signal channel " + option.channel,
                    onPress: TraceMessage.SelectedChannel({ channel: option.channel }),
                  })
                    .key(String(option.channel))
                    .attr("aria-pressed", String(channel === option.channel))
                    .children(String(option.channel)),
                ),
              ),
          Field(h, { class: "w-28 gap-1" }).children(
            FieldLabel(h, { for: "trace-frame" }).children("Source frame"),
            Input(h, {
              id: "trace-frame",
              ariaLabel: "Source frame",
              value: frame,
              onInput: (next) => TraceMessage.ChangedFrame({ frame: next }),
            }),
          ),
          Button(h, {
            size: "sm",
            variant: "outline",
            disabled: ordinal <= 0,
            onPress: selectFrame(times[Math.max(0, ordinal - 1)]!),
          }).children("Previous frame"),
          Button(h, {
            size: "sm",
            variant: "outline",
            disabled: ordinal >= times.length - 1,
            onPress: selectFrame(times[Math.min(times.length - 1, ordinal + 1)]!),
          }).children("Next frame"),
          point && channel !== null && time !== null
            ? h.a
                .class(
                  "inline-flex min-h-8 items-center bg-lisca-brand px-3 text-sm font-medium text-lisca-brand-foreground hover:bg-lisca-brand-hover focus-visible:ring-2 focus-visible:ring-ring",
                )
                .attr("data-testid", "open-annotate")
                .attr(
                  "href",
                  "/annotate?" +
                    new URLSearchParams({
                      workspace,
                      pos: String(pos),
                      roi: String(roi),
                      channel: String(channel),
                      time: String(time),
                      z: "0",
                      run,
                      sample,
                    }).toString(),
                )
                .children("Open frame " + time + " in Annotate")
            : undefined,
        ),
        point
          ? h.p
              .class("text-xs text-muted-foreground")
              .children(
                "Annotate opens the ROI image. Its editable overlay is separate from the area used for measurement.",
              )
          : undefined,
        model.error
          ? h.p.attr("role", "alert").class("text-destructive").children(model.error)
          : channel === null
            ? h.p.children("Select a signal channel to inspect its measurements.")
            : !data
              ? h.p.attr("role", "status").children("Reading measured fluorescence…")
              : !point
                ? h.p
                    .attr("role", "status")
                    .children(
                      "Choose a recorded source frame. Next frame returns to the first recorded frame.",
                    )
                : h.div.class("flex flex-wrap items-center gap-5").children(
                    h.div
                      .class("min-w-[min(100%,18rem)] flex-1")
                      .children(timeCourse(h, data.points, point)),
                    h.div
                      .class("flex min-w-[min(100%,19rem)] flex-1 flex-col gap-2")
                      .attr("aria-live", "polite")
                      .children(
                        h.dl
                          .class("grid grid-cols-2 gap-2")
                          .children(
                            value("Corrected (a.u.)", "trace-corrected", point.corrected),
                            value("Measured area (pixels)", "trace-area", point.area),
                            value("Background (a.u.)", "trace-background", point.background),
                            value("Raw sum (a.u.)", "trace-sum", point.sum),
                          ),
                        h.p
                          .class("border-t border-border pt-2 text-sm")
                          .attr("data-testid", "trace-fit")
                          .children(fitLabel(data.fit)),
                      ),
                  ),
      );
  },
});

export function measuredTrace<M>(
  h: Html.H<M>,
  workspace: string,
  progress: AnalysisProgress,
  selected: { readonly sample: string; readonly pos: number; readonly roi: number },
  position: RoiPosition,
) {
  const files = publishedTraces(workspace, progress, selected.sample, selected.pos);
  if (!files || !validTraceAxes(position, files)) {
    return h.p
      .class("text-xs text-muted-foreground")
      .children(
        position.times.length > MAX_FRAMES
          ? "This trace exceeds the 4,096-frame inspector limit. See Result files in Expert mode."
          : "The published signal channel or source frames could not be verified. Choose the crop manually in Annotate.",
      );
  }
  const props = {
    workspace,
    run: progress.requestId,
    ...selected,
    ...files,
    times: position.times.toSorted((a, b) => a - b),
  };
  // A new selection mounts a fresh reader. This also cancels the last fetch
  // and keeps its result out of history and out of any subsequent selection.
  return TraceInspector(h, { key: JSON.stringify(props), props });
}

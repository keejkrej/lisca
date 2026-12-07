import { Component, Mount } from "@effect/ui";
import type { Html } from "@effect/ui/html";
import type { AnnotationLabel, ContrastWindow } from "@lisca/contracts";
import { Button } from "@lisca/ui/button";
import { cn } from "@lisca/ui/cn";
import { Toggle } from "@lisca/ui/toggle";
import { ToggleGroup } from "@lisca/ui/toggle-group";
import { labelColorStyle, prepareFrameRgba } from "@lisca/utils";
import { Effect, Schema, Stream } from "effect";

const DrawComparisonFrame = Mount.make(
  "LiscaDrawComparisonFrame",
  {
    args: {
      width: Schema.Number,
      height: Schema.Number,
      pixels: Schema.declare((value): value is Uint16Array => value instanceof Uint16Array),
      min: Schema.Number,
      max: Schema.Number,
    },
  },
  (canvas: HTMLCanvasElement, initial, changes) =>
    Stream.concat(Stream.make(initial), changes).pipe(
      Stream.runForEach(({ width, height, pixels, min, max }) =>
        Effect.sync(() => {
          const ctx = canvas.getContext("2d");
          if (ctx === null) return;
          const pixelsRgba = prepareFrameRgba({
            width,
            height,
            pixels,
            pixelType: "uint16",
            appliedContrast: { min, max },
          });
          ctx.putImageData(new ImageData(new Uint8ClampedArray(pixelsRgba), width, height), 0, 0);
        }),
      ),
      Effect.as(Component.noop),
    ),
);

type ComparisonFrame = {
  readonly width: number;
  readonly height: number;
  readonly pixels: Uint16Array;
};

type AnnotationComparisonCell<M> = {
  readonly pos: number;
  readonly roi: number;
  readonly selected: boolean;
  readonly loading: boolean;
  readonly frame: ComparisonFrame | null;
  readonly label: AnnotationLabel | undefined;
  readonly labelText: string;
  readonly open: M;
};

export function AnnotationComparisonToolbar<M>(
  h: Html.H<M>,
  options: {
    readonly disabled: boolean;
    readonly columns: 4 | 5;
    readonly page: {
      readonly first: number;
      readonly last: number;
      readonly total: number;
      readonly previous?: M | undefined;
      readonly next?: M | undefined;
    } | null;
    readonly onToggle: (pressed: boolean) => M;
    readonly onSizeChange: (columns: 4 | 5) => M;
  },
) {
  const { page } = options;
  return h.div.class("mb-3 flex shrink-0 flex-wrap items-center justify-between gap-2").children(
    h.div.class("flex items-center gap-2").children(
      Toggle(h, {
        pressed: page !== null,
        disabled: options.disabled,
        size: "sm",
        variant: "outline",
        onToggle: ({ pressed }) => options.onToggle(pressed),
      }).children("Compare cells"),
      page === null
        ? undefined
        : ToggleGroup(h, {
            ariaLabel: "Grid size",
            size: "sm",
            variant: "outline",
            value: [String(options.columns)],
            items: [
              { value: "4", content: "4×4" },
              { value: "5", content: "5×5" },
            ],
            onChange: ([value]) =>
              value === "4" || value === "5"
                ? options.onSizeChange(value === "4" ? 4 : 5)
                : undefined,
          }),
    ),
    page === null || page.total === 0
      ? undefined
      : h.div.class("flex items-center gap-2").children(
          Button(h, {
            ariaLabel: "Previous grid page",
            disabled: page.previous === undefined,
            size: "sm",
            variant: "outline",
            onPress: page.previous,
          }).children("Previous"),
          h.span
            .class("text-xs text-muted-foreground tabular-nums")
            .attr("aria-live", "polite")
            .children(`${page.first}–${page.last} of ${page.total}`),
          Button(h, {
            ariaLabel: "Next grid page",
            disabled: page.next === undefined,
            size: "sm",
            variant: "outline",
            onPress: page.next,
          }).children("Next"),
        ),
  );
}

export function AnnotationComparisonGrid<M>(
  h: Html.H<M>,
  options: {
    readonly columns: 4 | 5;
    readonly contrast: ContrastWindow;
    readonly cells: readonly AnnotationComparisonCell<M>[];
  },
) {
  if (options.cells.length === 0) {
    return h.p
      .class("flex h-full items-center justify-center text-sm text-muted-foreground")
      .children("No ROIs match this channel, frame, and Z plane.");
  }
  return h.div.class("h-full overflow-auto").children(
    h.div
      .attr("role", "group")
      .attr("aria-label", "ROI comparison")
      .class(
        cn(
          "grid h-full min-h-100 gap-2 p-1",
          options.columns === 4 ? "grid-cols-4 grid-rows-4" : "grid-cols-5 grid-rows-5",
        ),
      )
      .children(
        options.cells.map(({ pos, roi, selected, loading, frame, label, labelText, open }) => {
          const name = `Position ${pos}, ROI ${roi}`;
          const color = label && labelColorStyle(label, true);
          const badge = h.span.class(
            "max-w-full truncate rounded-sm border border-transparent bg-muted px-1 text-[10px]",
          );
          return h.button
            .key(`${pos}:${roi}`)
            .attr("type", "button")
            .attr("aria-current", selected ? "true" : "false")
            .attr("aria-label", `Open ${name} · ${labelText}`)
            .attr("title", `${name} · ${labelText}`)
            .class(
              cn(
                "flex min-h-0 min-w-0 flex-col overflow-hidden rounded-sm border bg-background text-left hover:border-foreground focus-visible:outline-2 focus-visible:outline-offset-1",
                selected ? "border-foreground" : "border-border",
              ),
            )
            .on("click", () => open)
            .children(
              h.span
                .class("flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-black")
                .children(
                  frame === null
                    ? h.span
                        .class("px-1 text-center text-xs text-white")
                        .children(loading ? "Loading…" : "Frame unavailable")
                    : h.canvas
                        .attr("width", String(frame.width))
                        .attr("height", String(frame.height))
                        .attr("aria-hidden", "true")
                        .class("h-full w-full object-contain [image-rendering:pixelated]")
                        .onMount(
                          DrawComparisonFrame({
                            width: frame.width,
                            height: frame.height,
                            pixels: frame.pixels,
                            ...options.contrast,
                          }),
                        ),
                ),
              h.span
                .class("flex min-w-0 flex-wrap items-center justify-between gap-x-1 px-1.5 py-0.5")
                .children(
                  h.span
                    .class("truncate text-[10px] tabular-nums")
                    .children(`P${pos} / ROI ${roi}`),
                  (color === undefined ? badge : badge.attr("style", color)).children(labelText),
                ),
            );
        }),
      ),
  );
}

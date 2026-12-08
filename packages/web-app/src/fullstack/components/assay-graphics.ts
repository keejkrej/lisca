import type { Html } from "@effect/ui/html";
import { ASSAY_TYPE } from "@lisca/client/app/assay-document";

import type { ResearchFieldId } from "../research-fields";
import type { SelectableAssay } from "../routes";

type SelectableAssayId = typeof SelectableAssay.Type;

export interface AssayVisualSpec {
  readonly microscopySrc: string;
  readonly microscopyAlt: string;
  readonly microscopyCaption: string;
  readonly microscopyPlaceholder?: boolean;
  readonly plotSrc: string | null;
  readonly plotAlt: string;
  readonly plotCaption: string;
  readonly plotPlaceholder?: boolean;
}

const FIELD_MEDIA: Record<
  ResearchFieldId,
  {
    readonly src: string;
    readonly alt: string;
    readonly caption: string;
    readonly placeholder?: boolean;
  }
> = {
  "lnp-delivery": {
    src: "/assets/onboarding/field-lnp-delivery.webp",
    alt: "Fluorescent eGFP micropattern cell array with single-cell inset",
    caption: "eGFP micropattern array",
  },
  "cell-killing": {
    src: "/assets/onboarding/field-cell-killing.webp",
    alt: "Single cells on a micropattern array with per-ROI overlays",
    caption: "Patterned array · placeholder",
    placeholder: true,
  },
};

export const ASSAY_VISUALS: Record<SelectableAssayId, AssayVisualSpec> = {
  [ASSAY_TYPE.TRANSFECTION]: {
    microscopySrc: "/assets/onboarding/assay-transfection-microscopy.webp",
    microscopyAlt: "Single patterned cell expressing eGFP with cell mask outline",
    microscopyCaption: "Single-cell eGFP fluorescence & mask",
    plotSrc: "/assets/onboarding/assay-transfection-plot.webp",
    plotAlt: "Single-cell eGFP expression trace fitted for onset time t0 and translation rate",
    plotCaption: "Fitted onset time (t₀) & expression rate",
  },
  [ASSAY_TYPE.LNP_BINDING]: {
    microscopySrc: "/assets/onboarding/assay-lnp-binding-microscopy.webp",
    microscopyAlt: "Single patterned cell with fluorescent lipid nanoparticle puncta",
    microscopyCaption: "Bound fluorescent LNP puncta per cell",
    plotSrc: "/assets/onboarding/assay-lnp-binding-plot.webp",
    plotAlt: "Single-cell LNP spot count and mean spot intensity kinetics over 120 minutes",
    plotCaption: "Spot count & mean spot intensity kinetics",
  },
  [ASSAY_TYPE.KILLING_DEATH_REPORTER]: {
    microscopySrc: "/assets/onboarding/assay-killing-death-reporter-microscopy.webp",
    microscopyAlt: "Time-lapse microscopy ROI stack of a patterned cell with red death signal",
    microscopyCaption: "Death-reporter ROI stack · placeholder",
    microscopyPlaceholder: true,
    plotSrc: "/assets/onboarding/assay-killing-death-reporter-plot.webp",
    plotAlt: "Viability probability and Toto-3 death-reporter fluorescence traces over 40 hours",
    plotCaption: "Viability & Toto-3 fluorescence death curves",
  },
  [ASSAY_TYPE.KILLING_ENGAGEMENT]: {
    microscopySrc: "/assets/onboarding/assay-killing-engagement-microscopy.webp",
    microscopyAlt: "Multicellular micropatterned island with segmented cell boundaries",
    microscopyCaption: "Patterned island · placeholder",
    microscopyPlaceholder: true,
    plotSrc: null,
    plotAlt: "Schematic fluorescent engager count step trace per micropattern over time",
    plotCaption: "Engager count per pattern · placeholder",
    plotPlaceholder: true,
  },
};

function captionBadge<M>(h: Html.H<M>, text: string, placeholder = false) {
  return h.span
    .class(
      placeholder
        ? "border border-white/20 bg-black/70 px-1.5 py-0.5 font-mono text-[10px] text-white/80"
        : "border border-white/15 bg-black/70 px-1.5 py-0.5 font-mono text-[10px] text-white/90",
    )
    .children(text);
}

/**
 * Real microscopy hero image for Research Field cards (`LNP delivery` vs `Cell killing`).
 */
export function FieldGraphic<M>(h: Html.H<M>, fieldId: ResearchFieldId, className = "h-32 w-full") {
  const media = FIELD_MEDIA[fieldId];
  return h.div
    .class(`relative overflow-hidden border border-border/70 bg-black ${className}`)
    .children(
      h.img
        .attr("src", media.src)
        .attr("alt", media.alt)
        .attr("loading", "eager")
        .class("h-full w-full object-cover object-center"),
      h.div
        .class("pointer-events-none absolute right-2 bottom-2")
        .children(captionBadge(h, media.caption, media.placeholder)),
    );
}

/**
 * Compact real microscopy thumbnail for each assay card (Assay chooser & Onboarding Step 2).
 */
export function AssayGraphic<M>(
  h: Html.H<M>,
  assayId: SelectableAssayId,
  className = "h-16 w-16 shrink-0",
) {
  const media = ASSAY_VISUALS[assayId];
  return h.div
    .class(`relative overflow-hidden border border-border/70 bg-black ${className}`)
    .children(
      h.img
        .attr("src", media.microscopySrc)
        .attr("alt", media.microscopyAlt)
        .attr("loading", "eager")
        .class("h-full w-full object-cover object-center"),
    );
}

function EngagementPlaceholderPlot<M>(h: Html.H<M>) {
  return h
    .el("svg")
    .attrs({
      viewBox: "0 0 280 150",
      fill: "none",
      role: "img",
      "aria-label": ASSAY_VISUALS[ASSAY_TYPE.KILLING_ENGAGEMENT].plotAlt,
      class: "h-full w-full",
    })
    .children(
      h.el("path").attrs({
        d: "M34 18 V122 H260",
        stroke: "#64748b",
        "stroke-opacity": "0.55",
        "stroke-width": "1.5",
      }),
      ...[42, 68, 94].map((y) =>
        h
          .el("line")
          .key(`grid-${y}`)
          .attrs({
            x1: "34",
            y1: String(y),
            x2: "256",
            y2: String(y),
            stroke: "#94a3b8",
            "stroke-opacity": "0.25",
            "stroke-dasharray": "3 3",
          }),
      ),
      h.el("path").attrs({
        d: "M36 116 H68 V94 H102 V68 H134 V42 H178 V68 H212 V94 H254",
        stroke: "#007C9A",
        "stroke-width": "2.6",
        "stroke-linecap": "round",
        "stroke-linejoin": "round",
      }),
      h.el("path").attrs({
        d: "M36 116 H90 V94 H146 V68 H206 V94 H254",
        stroke: "#00A67D",
        "stroke-opacity": "0.65",
        "stroke-width": "2",
        "stroke-dasharray": "5 3",
        "stroke-linecap": "round",
        "stroke-linejoin": "round",
      }),
      h.el("circle").attrs({ cx: "134", cy: "42", r: "4", fill: "#007C9A" }),
      h.el("circle").attrs({ cx: "178", cy: "68", r: "4", fill: "#007C9A" }),
    );
}

/**
 * Side-by-side real microscopy + readout plot showcase for Onboarding Step 2.
 */
export function AssayShowcase<M>(h: Html.H<M>, assayId: SelectableAssayId) {
  const media = ASSAY_VISUALS[assayId];
  return h.div
    .class("grid grid-cols-1 gap-3 sm:grid-cols-[200px_minmax(0,1fr)]")
    .children(
      h.figure
        .class("flex flex-col overflow-hidden border border-border bg-card")
        .children(
          h.div
            .class("relative flex h-44 w-full items-center justify-center overflow-hidden bg-black")
            .children(
              h.img
                .attr("src", media.microscopySrc)
                .attr("alt", media.microscopyAlt)
                .attr("loading", "eager")
                .class("h-full w-full object-contain"),
            ),
          h.figcaption
            .class(
              "border-t border-border bg-card px-2.5 py-1.5 font-mono text-[10px] leading-4 text-muted-foreground",
            )
            .children(media.microscopyCaption),
        ),
      h.figure
        .class("flex flex-col overflow-hidden border border-border bg-card")
        .children(
          h.div
            .class(
              "relative flex h-44 w-full items-center justify-center overflow-hidden bg-white p-2.5",
            )
            .children(
              media.plotSrc !== null
                ? h.img
                    .attr("src", media.plotSrc)
                    .attr("alt", media.plotAlt)
                    .attr("loading", "eager")
                    .class("h-full w-full object-contain")
                : EngagementPlaceholderPlot(h),
            ),
          h.figcaption
            .class(
              "border-t border-border bg-card px-2.5 py-1.5 font-mono text-[10px] leading-4 text-muted-foreground",
            )
            .children(media.plotCaption),
        ),
    );
}

/**
 * Figure 1A from the companion LiSCA paper: micropatterning -> seeding -> time-lapse -> ROI stacks.
 */
export function PaperWorkflowFigure<M>(h: Html.H<M>) {
  return h.figure
    .class("flex flex-col overflow-hidden border border-border bg-card")
    .children(
      h.div
        .class("flex w-full items-center justify-center bg-white px-4 py-3")
        .children(
          h.img
            .attr("src", "/assets/onboarding/paper-workflow.webp")
            .attr(
              "alt",
              "LiSCA experimental workflow from micropattern fabrication and cell seeding to multi-channel time-lapse ROI stacks",
            )
            .attr("loading", "eager")
            .class("h-auto max-h-40 w-full object-contain"),
        ),
      h.figcaption
        .class("border-t border-border px-3.5 py-2 font-mono text-[10px] text-muted-foreground")
        .children(
          "Figure 1A · Micropattern array fabrication, cell seeding, time-lapse acquisition, and per-cell ROI stacks.",
        ),
    );
}

/**
 * Figure 2A from the companion LiSCA paper: array -> ROI stacks -> feature extraction -> table.
 */
export function PaperPipelineFigure<M>(h: Html.H<M>) {
  return h.figure
    .class("flex flex-col overflow-hidden border border-border bg-card")
    .children(
      h.div
        .class("flex w-full items-center justify-center bg-white px-3 py-2.5")
        .children(
          h.img
            .attr("src", "/assets/onboarding/paper-pipeline.webp")
            .attr(
              "alt",
              "LiSCA analysis pipeline from aligned micropattern stacks to cropped single-cell ROIs and quantitative tables",
            )
            .attr("loading", "eager")
            .class("h-auto max-h-28 w-full object-contain"),
        ),
      h.figcaption
        .class("border-t border-border px-3 py-1.5 font-mono text-[10px] text-muted-foreground")
        .children(
          "From time-lapse array to cropped per-cell ROI stacks, single-cell features, and analysis tables.",
        ),
    );
}

import { Command, Subscription, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Effect, Queue, Schema, Stream } from "effect";

import { Button } from "../../components/ui/button";
import { Icon } from "../../icons";
import { cn } from "../../lib/utils";
import { ModalScrim } from "../../patterns/modal/modal-scrim";

export const QuickGuideTopicIdSchema = Schema.Literals([
  "assay",
  "metadata",
  "align",
  "annotate",
  "analysis",
]);

export type QuickGuideTopicId = typeof QuickGuideTopicIdSchema.Type;

type QuickGuideStep = {
  readonly number: string;
  readonly title: string;
  readonly body: string;
};

type QuickGuideShortcut = {
  readonly keys: string;
  readonly label: string;
};

type QuickGuideFieldRef = {
  readonly id: string;
  readonly label: string;
  readonly body: string;
};

type QuickGuideTopic = {
  readonly eyebrow: string;
  readonly title: string;
  readonly subtitle: string;
  readonly steps: readonly QuickGuideStep[];
  readonly fields: readonly QuickGuideFieldRef[];
  readonly shortcuts: readonly QuickGuideShortcut[];
  readonly manualPath: string;
};

const MANUAL_BASE_URL = "https://keejkrej.github.io/lisca/";
const OPEN_QUICK_GUIDE_EVENT = "lisca:open-quick-guide";

export const QUICK_GUIDE_TOPICS: Record<QuickGuideTopicId, QuickGuideTopic> = {
  assay: {
    eyebrow: "Step 01 · Assay",
    title: "Choose an assay",
    subtitle:
      "Select the single-cell workflow that matches your acquisition and open or create a workspace.",
    steps: [
      {
        number: "01",
        title: "Pick the assay module",
        body: "Choose Transfection, Killing (death reporter or engagement), or LNP binding. Each module preconfigures required channels and downstream plots.",
      },
      {
        number: "02",
        title: "Create or resume a workspace",
        body: "Point LiSCA at an empty folder for a new experiment or reopen an existing workspace with assay.json.",
      },
      {
        number: "03",
        title: "Continue to Metadata",
        body: "LiSCA saves assay.json in the workspace root and advances to source, channel, and sample mapping.",
      },
    ],
    fields: [
      {
        id: "workspace",
        label: "Output folder (Workspace)",
        body: "The folder where LiSCA writes assay.json, alignment state, cropped ROI stacks, annotations, and analysis figures. Raw microscopy files stay untouched in their original location.",
      },
    ],
    shortcuts: [
      { keys: "Ctrl/⌘ 1–5", label: "Jump between LiSCA steps" },
      { keys: "Ctrl/⌘ E", label: "Toggle Basic / Expert view" },
    ],
    manualPath: "",
  },
  metadata: {
    eyebrow: "Step 02 · Metadata",
    title: "Link source & map conditions",
    subtitle:
      "Read microscope metadata from ND2, CZI, or a templated image folder without duplicating raw movie bytes.",
    steps: [
      {
        number: "01",
        title: "Attach the raw acquisition",
        body: "Select an ND2, CZI, or image folder. For folders, use {p}/{t}/{c}/{z} tokens; digit length is flexible (Pos1 and Pos001 both match Pos{p}).",
      },
      {
        number: "02",
        title: "Assign channels & output folder",
        body: "Set the Segmentation channel (phase contrast/brightfield for cell masks) and Signal channel (fluorescence/particles), plus frame interval and Output folder.",
      },
      {
        number: "03",
        title: "Group positions & continue",
        body: "Pick detected positions per sample using their actual NIS/ZEN or folder labels, then click Save & Continue to Align.",
      },
    ],
    fields: [
      {
        id: "output-folder",
        label: "Output folder",
        body: "Destination folder (the workspace) where LiSCA saves assay.json, grid alignments, cropped ROI TIFFs, and analysis outputs. Use a local drive on Windows to avoid network-drive locks.",
      },
      {
        id: "segmentation-channel",
        label: "Segmentation channel",
        body: "Brightfield or phase-contrast channel used for automatic Otsu cell masking inside each cropped ROI. It determines which pixels belong to the cell vs. local background (unless Skip segmentation is enabled).",
      },
      {
        id: "signal-channel",
        label: "Signal channel",
        body: "Fluorescence reporter, PI death-reporter, T-cell engager, or LNP spot channel quantified on raw pixel intensities inside each ROI.",
      },
      {
        id: "skip-segmentation",
        label: "Skip segmentation",
        body: "Off: masks the cell from phase contrast and subtracts median intensity outside the mask. On: sums the full ROI crop and subtracts the 10th-percentile crop intensity per frame. Use On when phase contrast masks are unreliable.",
      },
      {
        id: "pi-threshold",
        label: "PI intensity threshold",
        body: "Optional cutoff in background-corrected PI fluorescence units. When set, Analysis adds frame-by-frame alive vs. dead counts and a dashed cutoff line on PI trace plots.",
      },
      {
        id: "positions",
        label: "Sample positions",
        body: "Select detected positions by their actual NIS/ZEN or folder numbers. Each sample card maps a named condition (e.g. control vs. treatment) to its microscope positions.",
      },
    ],
    shortcuts: [
      { keys: "Ctrl/⌘ S", label: "Save metadata" },
      { keys: "Ctrl/⌘ 1–5", label: "Switch LiSCA step" },
    ],
    manualPath: "workflow/#1-import-metadata",
  },
  align: {
    eyebrow: "Step 03 · Align & Crop",
    title: "Register the micropattern grid",
    subtitle:
      "Fit the lattice to each position, exclude empty or multi-cell islands, and crop single-cell ROI stacks.",
    steps: [
      {
        number: "01",
        title: "Auto-detect or refine the grid",
        body: "Run Detect on the pattern channel, then drag or adjust geometry. Expert mode (Ctrl/⌘ E) unlocks Z-plane navigation, numeric grid fields, and Drift keyframes (set Reference, then Set keyframe on shifted frames).",
      },
      {
        number: "02",
        title: "Exclude empty & multi-cell spots",
        body: "Use Edge exclude, Log-std exclude, or Edit mode clicks to exclude empty, debris, or multi-cell islands. Segmentation does not split two cells on one spot.",
      },
      {
        number: "03",
        title: "Contrast & Crop ROIs",
        body: "Images load raw. Adjusting Contrast locks the display window across all frames and never affects fluorescence analysis. Save each position, then run Crop; if one position fails, finished positions are kept.",
      },
    ],
    fields: [
      {
        id: "contrast",
        label: "Display contrast",
        body: "Visual-only brightness/contrast window. Frames load at raw bit depth; dragging Min/Max or clicking Auto locks the window across frames and positions without ever altering analysis pixels.",
      },
      {
        id: "drift",
        label: "Drift keyframes (Expert)",
        body: "Set Reference on an anchor frame, move to a drifted timepoint, shift the grid or enter dx/dy, and click Set keyframe. Crop linearly interpolates stage motion between keyframes.",
      },
      {
        id: "exclusions",
        label: "Multi-cell & empty exclusions",
        body: "Automatic segmentation measures total cell pixels per ROI and does not separate touching cells. Exclude empty or multi-cell islands in Edit mode before running Crop.",
      },
    ],
    shortcuts: [
      { keys: "← / → or [ / ]", label: "Previous / next time frame" },
      { keys: "1–4", label: "Pan, Rotate, Spacing, Size" },
      { keys: "Ctrl/⌘ ←/→", label: "Previous / next position" },
      { keys: "Ctrl/⌘ S", label: "Save current position" },
    ],
    manualPath: "workflow/#2-align-and-crop",
  },
  annotate: {
    eyebrow: "Step 04 · Annotate",
    title: "Inspect crops & optional labels",
    subtitle:
      "Annotate is optional for fluorescence assays—you do not need to label cells before Analysis, and it is separate from Metadata's automatic Otsu cell segmentation.",
    steps: [
      {
        number: "01",
        title: "Classification (whole ROI)",
        body: "Click a label button in the right rail to tag the whole ROI frame—no drawing on the image is needed. Use Compare cells (4×4 or 5×5) to scan many ROIs at once.",
      },
      {
        number: "02",
        title: "Segmentation (cell pixels)",
        body: "Switch to Segmentation mode to paint only the cell pixels with Brush (1), Lasso (2), or Smart (3) points. This creates manual ground-truth masks.",
      },
      {
        number: "03",
        title: "Save or skip to Analysis",
        body: "Save stores labels and masks for the current ROI frame. To drop unwanted spots from Analysis, exclude them in Align before Crop or via the Analysis Traces inspector.",
      },
    ],
    fields: [
      {
        id: "classification-vs-segmentation",
        label: "Classification vs. Segmentation",
        body: "Classification tags the entire ROI with one click (no painting on the image). Segmentation paints only the pixels belonging to the cell to create manual masks.",
      },
    ],
    shortcuts: [
      { keys: "← / → or [ / ]", label: "Previous / next time frame" },
      { keys: "1–5", label: "Brush, Lasso, Smart, Erase, Zoom" },
      { keys: "Shift 1–9", label: "Select or toggle label" },
      { keys: "Ctrl/⌘ S", label: "Save current ROI" },
    ],
    manualPath: "workflow/#3-annotate",
  },
  analysis: {
    eyebrow: "Step 05 · Analysis",
    title: "Quantify traces & export figures",
    subtitle:
      "Run assay pipelines on raw cropped ROIs to produce per-cell kinetics, survival curves, CSV/XLSX tables, and plots.",
    steps: [
      {
        number: "01",
        title: "Raw-data quantification",
        body: "Analysis always uses raw pixel intensities (viewer contrast never affects numbers). Background is the median outside the Otsu cell mask, or the 10th percentile of the crop for Skip segmentation and PI death reporter.",
      },
      {
        number: "02",
        title: "Read summaries & inspect outliers",
        body: "Summary plots show the 25th–75th percentile IQR as a shaded band, solid median, and dashed mean. Use Traces inspector to open a suspicious ROI in Annotate or exclude it and rerun.",
      },
      {
        number: "03",
        title: "Export tables & raw crops",
        body: "All figures, CSV/XLSX workbooks, and per-ROI TIFF stacks are saved under roi/, analysis/, and results/ in your output folder for custom plotting.",
      },
    ],
    fields: [
      {
        id: "background",
        label: "Background subtraction",
        body: "Transfection (mask on) subtracts the per-frame median intensity outside the Otsu cell mask. Skip segmentation and PI death reporter subtract the per-frame 10th percentile of the crop.",
      },
      {
        id: "mask-area",
        label: "Mask area",
        body: "Total segmented cell pixels inside each ROI from automatic Otsu phase-contrast segmentation—not the full crop area. Unusually large areas often indicate double cells.",
      },
      {
        id: "summary-iqr",
        label: "IQR, median & mean",
        body: "The shaded translucent band spans the 25th–75th percentile (IQR), the solid line is the median, and the dashed line is the mean.",
      },
    ],
    shortcuts: [
      { keys: "Ctrl/⌘ K", label: "Open task center" },
      { keys: "1–9", label: "Switch result plot section" },
      { keys: "Ctrl/⌘ 1–5", label: "Switch LiSCA step" },
    ],
    manualPath: "workflow/#4-analyze",
  },
};

const OpenFieldHelpCommand = Command.make(
  "LiscaOpenFieldHelp",
  { args: { topic: QuickGuideTopicIdSchema, fieldId: Schema.String } },
  ({ topic, fieldId }) =>
    Effect.sync(() => {
      if (typeof window !== "undefined") {
        window.dispatchEvent(
          new CustomEvent(OPEN_QUICK_GUIDE_EVENT, { detail: { topic, fieldId } }),
        );
      }
    }),
);

const FieldHelpMessage = UiSchema.TaggedEnum({
  Clicked: {},
});

/**
 * Compact `(i)` trigger placed beside key form labels that jumps straight to
 * the centralized Quick Guide entry for that field.
 */
export const FieldHelpButton = Html.component({
  name: "LiscaFieldHelpButton",
  props: Schema.Struct({
    topic: QuickGuideTopicIdSchema,
    fieldId: Schema.String,
    label: Schema.String,
  }),
  model: Schema.Struct({}),
  message: FieldHelpMessage,
}).make({
  init: () => ({}),
  update: {
    Clicked: ($) =>
      $.run(
        OpenFieldHelpCommand.make({
          topic: $.props.topic,
          fieldId: $.props.fieldId,
        }).pipe(Command.asNoop),
      ),
  },
  view: (h) =>
    Button(h, {
      ariaLabel: `Help: ${h.props.label}`,
      class: "size-5 rounded-full text-muted-foreground hover:text-foreground",
      size: "icon-sm",
      title: `Explain ${h.props.label}`,
      type: "button",
      variant: "ghost",
      onPress: FieldHelpMessage.Clicked(),
    }).children(Icon(h, "info", { class: "size-3.5" })),
});

const HelpDialogMessage = UiSchema.TaggedEnum({
  Opened: { fieldId: Schema.NullOr(Schema.String) },
  SelectedField: { fieldId: Schema.String },
  Closed: {},
});

export const ShellHelpDialog = Html.component({
  name: "ShellHelpDialog",
  props: Schema.Struct({
    topic: QuickGuideTopicIdSchema,
    class: Schema.optional(Schema.String),
  }),
  model: Schema.Struct({
    open: Schema.Boolean,
    selectedFieldId: Schema.NullOr(Schema.String),
  }),
  message: HelpDialogMessage,
}).make({
  init: () => ({ open: false, selectedFieldId: null }),
  update: {
    Opened: ($, { fieldId }) => $.evolve({ open: true, selectedFieldId: fieldId }),
    SelectedField: ($, { fieldId }) => $.evolve({ selectedFieldId: fieldId }),
    Closed: ($) => $.evolve({ open: false }),
  },
  subscriptions: ({ props }) => [
    Subscription.make(
      `quick-guide-field-listener:${props.topic}`,
      Stream.callback<typeof HelpDialogMessage.Type>((queue) => {
        if (typeof window === "undefined") return Effect.void;
        const handler = (event: Event) => {
          const detail = (event as CustomEvent<{ topic?: string; fieldId?: string }>).detail;
          if (!detail || (detail.topic && detail.topic !== props.topic)) return;
          Queue.offerUnsafe(queue, HelpDialogMessage.Opened({ fieldId: detail.fieldId ?? null }));
        };
        window.addEventListener(OPEN_QUICK_GUIDE_EVENT, handler);
        return Effect.addFinalizer(() =>
          Effect.sync(() => {
            window.removeEventListener(OPEN_QUICK_GUIDE_EVENT, handler);
          }),
        );
      }),
    ),
  ],
  view: (h, model) => {
    const topic = QUICK_GUIDE_TOPICS[h.props.topic];
    const manualUrl = `${MANUAL_BASE_URL}${topic.manualPath}`;
    const activeField =
      topic.fields.find((entry) => entry.id === model.selectedFieldId) ?? topic.fields[0] ?? null;

    return h.span.class("inline-flex").children(
      Button(h, {
        ariaLabel: "Quick guide",
        class: cn("size-7", h.props.class),
        size: "icon",
        title: "Quick guide",
        type: "button",
        variant: "outline",
        onPress: HelpDialogMessage.Opened({ fieldId: null }),
      }).children(Icon(h, "info", { class: "size-4" })),
      model.open
        ? ModalScrim(h, {
            maxWidth: "xl",
            surfaceClass: "gap-0 overflow-hidden p-0",
            ariaLabelledby: "lisca-quick-guide-title",
            onDismiss: () => HelpDialogMessage.Closed(),
            children: [
              h.div
                .class("flex items-start justify-between gap-4 border-b border-border px-5 py-4")
                .children(
                  h.div
                    .class("space-y-1")
                    .children(
                      h.p
                        .class(
                          "font-mono text-[11px] font-medium uppercase tracking-[0.16em] text-muted-foreground",
                        )
                        .children(topic.eyebrow),
                      h.h2
                        .attr("id", "lisca-quick-guide-title")
                        .class("text-lg font-semibold text-foreground")
                        .children(topic.title),
                      h.p.class("text-sm text-muted-foreground").children(topic.subtitle),
                    ),
                  Button(h, {
                    ariaLabel: "Close quick guide",
                    size: "icon-sm",
                    type: "button",
                    variant: "ghost",
                    onPress: HelpDialogMessage.Closed(),
                  }).children(Icon(h, "x")),
                ),
              h.div.class("flex max-h-[70vh] flex-col gap-5 overflow-y-auto p-5").children(
                topic.fields.length > 0 && activeField !== null
                  ? h.div.class("space-y-2").children(
                      h.p
                        .class(
                          "font-mono text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground",
                        )
                        .children("Field & concept reference"),
                      h.div
                        .class(
                          "grid grid-cols-1 gap-3 border border-border bg-card p-3 sm:grid-cols-[11rem_minmax(0,1fr)]",
                        )
                        .children(
                          h.div.class("flex flex-col gap-1").children(
                            ...topic.fields.map((entry) =>
                              Button(h, {
                                class:
                                  "h-auto justify-start whitespace-normal px-2.5 py-1.5 text-left text-xs",
                                size: "sm",
                                type: "button",
                                variant: entry.id === activeField.id ? "selected" : "ghost",
                                onPress: HelpDialogMessage.SelectedField({ fieldId: entry.id }),
                              })
                                .key(entry.id)
                                .children(entry.label),
                            ),
                          ),
                          h.div
                            .class(
                              "flex flex-col gap-1.5 border-t border-border pt-2.5 sm:border-t-0 sm:border-l sm:pt-0 sm:pl-3",
                            )
                            .children(
                              h.p
                                .class("text-sm font-semibold text-foreground")
                                .children(activeField.label),
                              h.p
                                .class("text-xs leading-relaxed text-muted-foreground")
                                .children(activeField.body),
                            ),
                        ),
                    )
                  : undefined,
                h.ol.class("flex flex-col gap-2.5").children(
                  ...topic.steps.map((step) =>
                    h.li
                      .key(step.number)
                      .class(
                        "grid grid-cols-[2rem_minmax(0,1fr)] items-start gap-3 border border-border bg-muted/20 p-3",
                      )
                      .children(
                        h.span
                          .class("font-mono text-xs font-semibold text-muted-foreground")
                          .children(step.number),
                        h.div
                          .class("space-y-1")
                          .children(
                            h.p.class("text-sm font-medium text-foreground").children(step.title),
                            h.p
                              .class("text-xs leading-relaxed text-muted-foreground")
                              .children(step.body),
                          ),
                      ),
                  ),
                ),
                h.div
                  .class("space-y-2")
                  .children(
                    h.p
                      .class(
                        "font-mono text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground",
                      )
                      .children("Keyboard shortcuts"),
                    h.div
                      .class("grid grid-cols-1 gap-2 sm:grid-cols-2")
                      .children(
                        ...topic.shortcuts.map((shortcut) =>
                          h.div
                            .key(shortcut.keys)
                            .class(
                              "flex items-center justify-between gap-2 border border-border px-2.5 py-1.5 text-xs",
                            )
                            .children(
                              h.span
                                .class("truncate text-muted-foreground")
                                .children(shortcut.label),
                              h.kbd
                                .class(
                                  "shrink-0 bg-muted px-1.5 py-0.5 font-mono text-[11px] font-medium text-foreground",
                                )
                                .children(shortcut.keys),
                            ),
                        ),
                      ),
                  ),
              ),
              h.div
                .class(
                  "flex items-center justify-between gap-3 border-t border-border bg-muted/20 px-5 py-3",
                )
                .children(
                  h.div.class("flex items-center gap-4").children(
                    h.a
                      .class(
                        "inline-flex items-center gap-1.5 text-xs font-medium text-foreground underline-offset-4 hover:underline",
                      )
                      .attr("href", manualUrl)
                      .attr("rel", "noreferrer")
                      .attr("target", "_blank")
                      .children(
                        h.span.children("Open full manual"),
                        Icon(h, "arrow-square-out", { class: "size-3.5" }),
                      ),
                    h.a
                      .class(
                        "inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground underline-offset-4 hover:text-foreground hover:underline",
                      )
                      .attr("href", `${MANUAL_BASE_URL}troubleshooting/`)
                      .attr("rel", "noreferrer")
                      .attr("target", "_blank")
                      .children(
                        h.span.children("Troubleshooting"),
                        Icon(h, "arrow-square-out", { class: "size-3.5" }),
                      ),
                  ),
                  Button(h, {
                    size: "sm",
                    type: "button",
                    variant: "outline",
                    onPress: HelpDialogMessage.Closed(),
                  }).children("Done"),
                ),
            ],
          })
        : undefined,
    );
  },
});

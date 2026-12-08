import { UiSchema } from "@effect/ui";
import type { Html } from "@effect/ui/html";
import { Html as HtmlRuntime } from "@effect/ui/html";
import { buildAnnotationToolActions } from "@lisca/instrument";
import { createDefaultAlignGrid } from "@lisca/utils";
import { Button } from "@lisca/ui/button";
import { PanelSection, RailControlStack, RailSectionStack } from "@lisca/ui/patterns";
import { Schema } from "effect";

import {
  AlignDriftRail,
  AlignGridRail,
  AlignSelectionRail,
  AlignToolSection,
  AnnotationControlRail,
  AnnotationToolGrid,
  ContrastControl,
  FrameNavigation,
} from "../instrument";
import { ProductShell, type ProductSection } from "./product-shell";

const idleGrid = createDefaultAlignGrid();

/** Full Align instrument rail with every control present but inactive. */
export function idleAlignRail<M>(h: Html.H<M>, noop: M) {
  const ignore = (_?: unknown) => noop;
  return RailSectionStack(h, {
    class:
      "[&_button]:transition-none [&_button:not([data-rail-nav]):not([data-unavailable])]:disabled:opacity-100 [&_button:not([data-rail-nav]):not([data-unavailable])]:disabled:saturate-100",
  }).children(
    FrameNavigation(h, {
      key: "align-navigation",
      channel: {
        value: 0,
        options: [],
        disabled: true,
        onChange: ignore,
        onPrevious: noop,
        onNext: noop,
        previousDisabled: true,
        nextDisabled: true,
      },
      frame: {
        value: 0,
        min: 0,
        max: 0,
        step: 1,
        disabled: true,
        onPrevious: noop,
        onNext: noop,
        previousDisabled: true,
        nextDisabled: true,
      },
      sectionAppearance: "rail",
    }),
    ContrastControl(h, {
      key: "align-contrast",
      frame: null,
      contrast: null,
      contrastLocked: false,
      sectionAppearance: "rail",
      onContrastChange: ignore,
      onContrastLockedChange: ignore,
    }),
    AlignGridRail(h, {
      key: "align-geometry",
      grid: idleGrid,
      disabled: true,
      sectionAppearance: "rail",
      railPart: "geometry",
      onGridChange: ignore,
    }),
    AlignDriftRail(h, {
      key: "align-drift",
      drift: null,
      time: 0,
      times: [],
      frame: null,
      assayDefaultTime: null,
      disabled: true,
      onDeltaChange: ignore,
      onSetKeyframe: noop,
      onClearKeyframe: noop,
      onClearDrift: noop,
      onSetReference: noop,
    }),
    AlignGridRail(h, {
      key: "align-grid",
      grid: idleGrid,
      disabled: true,
      sectionAppearance: "rail",
      railPart: "grid",
      onGridChange: ignore,
    }),
    AlignToolSection(h, {
      key: "align-tools",
      mode: "pan",
      spacingZoomLocked: false,
      patternZoomLocked: false,
      placement: "rail",
      shortcutsEnabled: false,
      onModeChange: ignore,
      onSpacingZoomLockedChange: ignore,
      onPatternZoomLockedChange: ignore,
    }),
    AlignSelectionRail(h, {
      key: "align-selection",
      disabled: true,
      frame: null,
      grid: idleGrid,
      excludedPatterns: [],
      visibleCounts: { included: 0, excluded: 0 },
      manualExclusionEnabled: false,
      variationExcludePreview: null,
      sectionAppearance: "rail",
      showVariationExcludeDialog: false,
      onManualExclusionEnabledChange: ignore,
      onExcludedPatternsChange: ignore,
      onVariationExclude: noop,
      onApplyVariationExclude: noop,
      onCancelVariationExclude: noop,
      onVariationExcludeThresholdChange: ignore,
    }),
    PanelSection(h, {
      key: "align-action",
      appearance: "rail",
      title: "Action",
      children: RailControlStack(h).children(
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          type: "button",
          variant: "outline",
        }).children("Save"),
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          type: "button",
          variant: "outline",
        })
          .attr("data-rail-nav", "")
          .children("Back"),
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          type: "button",
          variant: "outline",
        })
          .attr("data-rail-nav", "")
          .children("Next"),
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          type: "button",
        }).children("Crop"),
      ),
    }),
  );
}

/** Annotate instrument rail with navigation, controls, and actions inactive. */
export function idleAnnotateRail<M>(h: Html.H<M>, noop: M) {
  const ignore = (_?: unknown) => noop;
  const emptyAnnotation = {
    current: { classificationLabelId: null as string | null, mask: new Uint8Array() },
    dirty: false,
    canUndo: false,
    canRedo: false,
    undo: noop,
    redo: noop,
    discard: noop,
    commit: (_value: { classificationLabelId: string | null; mask: Uint8Array }) => noop,
  };
  return RailSectionStack(h).children(
    FrameNavigation(h, {
      key: "annotate-navigation",
      channel: {
        value: 0,
        options: [],
        disabled: true,
        onChange: ignore,
        onPrevious: noop,
        onNext: noop,
        previousDisabled: true,
        nextDisabled: true,
      },
      frame: {
        value: 0,
        min: 0,
        max: 0,
        step: 1,
        disabled: true,
        onPrevious: noop,
        onNext: noop,
        previousDisabled: true,
        nextDisabled: true,
      },
      sectionAppearance: "rail",
    }),
    ContrastControl(h, {
      key: "annotate-contrast",
      frame: null,
      contrast: null,
      contrastLocked: false,
      sectionAppearance: "rail",
      onContrastChange: ignore,
      onContrastLockedChange: ignore,
    }),
    AnnotationControlRail(h, {
      key: "annotate-controls",
      labels: [],
      mode: "segmentation",
      overlayOpacity: 0.45,
      brushSize: 12,
      activeLabelId: null,
      annotation: emptyAnnotation,
      canEdit: false,
      workspacePath: null,
      frame: null,
      setMode: ignore,
      setOverlayOpacity: ignore,
      setBrushSize: ignore,
      setActiveLabelId: ignore,
      openLabelDialog: noop,
      sectionAppearance: "rail",
      insertAfterMode: AnnotationToolGrid(h, {
        canEditTools: false,
        toolActions: buildAnnotationToolActions("brush", ignore, true),
      }),
    }),
    PanelSection(h, {
      key: "annotate-actions",
      appearance: "rail",
      title: "Action",
      children: RailControlStack(h).children(
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          variant: "outline",
        }).children("Save"),
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          variant: "outline",
        }).children("Back"),
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          variant: "outline",
        }).children("Next"),
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
        }).children("Analyze"),
      ),
    }),
  );
}

/** Analysis instrument rail with the usual Action controls inactive. */
export function idleAnalysisRail<M>(h: Html.H<M>) {
  return RailSectionStack(h).children(
    PanelSection(h, {
      key: "analysis-action",
      appearance: "rail",
      title: "Action",
      children: RailControlStack(h).children(
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          type: "button",
        }).children("Start analysis"),
        Button(h, {
          class: "w-full justify-center",
          disabled: true,
          size: "sm",
          type: "button",
          variant: "outline",
        }).children("Refresh results"),
      ),
    }),
  );
}

export type IdleStageShellOptions<M> = {
  readonly active: Extract<ProductSection, "align" | "annotate" | "analysis">;
  readonly title: string;
  readonly openAssay: M;
  readonly detail?: string | undefined;
};

const IdleRailMessage = UiSchema.TaggedEnum({ Ignore: {} });

const IdleAlignRailHost = HtmlRuntime.component({
  name: "IdleAlignRailHost",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: IdleRailMessage,
}).make({
  init: () => ({}),
  update: { Ignore: ($) => $.model },
  view: (h) => idleAlignRail(h, IdleRailMessage.Ignore()),
});

const IdleAnnotateRailHost = HtmlRuntime.component({
  name: "IdleAnnotateRailHost",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: IdleRailMessage,
}).make({
  init: () => ({}),
  update: { Ignore: ($) => $.model },
  view: (h) => idleAnnotateRail(h, IdleRailMessage.Ignore()),
});

/** Idle Align rail that can mount under status shells with `message: never`. */
export function IdleAlignRailHostView<M>(h: Html.H<M>, key = "idle-align-rail") {
  return IdleAlignRailHost(h, { key, props: {} });
}

/** Idle Annotate rail that can mount under status shells with `message: never`. */
export function IdleAnnotateRailHostView<M>(h: Html.H<M>, key = "idle-annotate-rail") {
  return IdleAnnotateRailHost(h, { key, props: {} });
}

/** Empty Align/Annotate/Analysis stage that keeps the full instrument chrome. */
export function IdleStageShell<M>(h: Html.H<M>, options: IdleStageShellOptions<M>) {
  const right =
    options.active === "align"
      ? idleAlignRail(h, options.openAssay)
      : options.active === "annotate"
        ? idleAnnotateRail(h, options.openAssay)
        : idleAnalysisRail(h);

  return ProductShell(h, {
    active: options.active,
    workspacePath: undefined,
    showExpert: options.active !== "analysis",
    contentClass: "h-full items-center justify-center px-6 py-10",
    right,
    children: h.div
      .class("flex max-w-sm flex-col items-center gap-3 text-center")
      .children(
        h.p.class("font-medium text-foreground").children(options.title),
        h.p
          .class("text-sm text-muted-foreground")
          .children(options.detail ?? "Open an assay to continue."),
        Button(h, { variant: "outline", size: "sm", onPress: options.openAssay }).children(
          "Go to Assay",
        ),
      ),
  });
}

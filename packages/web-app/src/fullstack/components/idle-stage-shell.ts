import { UiSchema } from "@effect/ui";
import type { Html } from "@effect/ui/html";
import { Html as HtmlRuntime } from "@effect/ui/html";
import { RoiFrameNavigation } from "@lisca/instrument";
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
  ContrastControl,
  FrameNavigation,
} from "../instrument";
import { ProductExpertMode, ProductShell } from "./product-shell";
import { noAssay, StageMessage } from "./stage-message";

const idleGrid = createDefaultAlignGrid();

/** Full Align instrument rail with every control present but inactive. */
export function idleAlignRail<M>(h: Html.H<M>, noop: M, expert = false) {
  const ignore = (_?: unknown) => noop;
  return RailSectionStack(h, {
    class:
      "[&_button]:transition-none [&_button:not([data-rail-nav]):not([data-unavailable])]:disabled:opacity-100 [&_button:not([data-rail-nav]):not([data-unavailable])]:disabled:saturate-100",
  }).children(
    FrameNavigation(h, {
      key: "align-navigation",
      position: expert
        ? {
            value: 0,
            options: [],
            disabled: true,
            onChange: ignore,
            onPrevious: noop,
            onNext: noop,
            previousDisabled: true,
            nextDisabled: true,
          }
        : undefined,
      zPlane: expert
        ? {
            value: 0,
            min: 0,
            max: 0,
            step: 1,
            disabled: true,
            onPrevious: noop,
            onNext: noop,
            previousDisabled: true,
            nextDisabled: true,
          }
        : undefined,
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
    expert
      ? AlignGridRail(h, {
          key: "align-geometry",
          grid: idleGrid,
          disabled: true,
          sectionAppearance: "rail",
          railPart: "geometry",
          onGridChange: ignore,
        })
      : undefined,
    expert
      ? AlignDriftRail(h, {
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
        })
      : undefined,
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
      spacingZoomLocked: true,
      patternZoomLocked: true,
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
export function idleAnnotateRail<M>(h: Html.H<M>, noop: M, expert = false) {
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
    RoiFrameNavigation(h, {
      key: "annotate-navigation",
      standard: !expert,
      scan: null,
      position: null,
      selection: { pos: 0, roi: 0, channel: 0, timeIndex: 0, zIndex: 0 },
      onSelectionChange: ignore,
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
      mode: "classification",
      overlayOpacity: 0.35,
      brushSize: 4,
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
export function AnalysisSummary<M>(h: Html.H<M>, assay: string, files: number) {
  return PanelSection(h, {
    key: "analysis-summary",
    appearance: "rail",
    title: "Analysis",
    children: h.dl
      .class("grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[13px]")
      .children(
        h.dt.class("text-muted-foreground").children("Assay"),
        h.dd.class("truncate text-right").children(assay),
        h.dt.class("text-muted-foreground").children("Files"),
        h.dd.class("text-right tabular-nums").children(String(files)),
      ),
  });
}

const IdleAnalysisRailHost = HtmlRuntime.component({
  name: "IdleAnalysisRailHost",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: Schema.Never,
  reads: { expertMode: { owner: ProductExpertMode, optional: true } },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) =>
    RailSectionStack(h).children(
      h.reads.expertMode?.enabled ? AnalysisSummary(h, "—", 0) : undefined,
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
          }).children("Save PDF"),
        ),
      }),
    ),
});

export function idleAnalysisRail<M>(h: Html.H<M>) {
  return IdleAnalysisRailHost(h, { key: "idle-analysis-rail", props: {} });
}

const IdleRailMessage = UiSchema.TaggedEnum({ Ignore: {} });

// Tools and mode toggles have their own focusable buttons even without a frame.
function inactiveControls<M>(h: Html.H<M>) {
  return h.fieldset.disabled(true).class("w-full min-w-0 border-0 p-0");
}

const IdleAlignRailHost = HtmlRuntime.component({
  name: "IdleAlignRailHost",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: IdleRailMessage,
  reads: { expertMode: { owner: ProductExpertMode, optional: true } },
}).make({
  init: () => ({}),
  update: { Ignore: ($) => $.model },
  view: (h) =>
    inactiveControls(h).children(
      idleAlignRail(h, IdleRailMessage.Ignore(), h.reads.expertMode?.enabled),
    ),
});

const IdleAnnotateRailHost = HtmlRuntime.component({
  name: "IdleAnnotateRailHost",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: IdleRailMessage,
  reads: { expertMode: { owner: ProductExpertMode, optional: true } },
}).make({
  init: () => ({}),
  update: { Ignore: ($) => $.model },
  view: (h) =>
    inactiveControls(h).children(
      idleAnnotateRail(h, IdleRailMessage.Ignore(), h.reads.expertMode?.enabled),
    ),
});

/** Idle Align rail that can mount under status shells with `message: never`. */
export function IdleAlignRailHostView<M>(h: Html.H<M>, key = "idle-align-rail") {
  return IdleAlignRailHost(h, { key, props: {} });
}

/** Idle Annotate rail that can mount under status shells with `message: never`. */
export function IdleAnnotateRailHostView<M>(h: Html.H<M>, key = "idle-annotate-rail") {
  return IdleAnnotateRailHost(h, { key, props: {} });
}

export function IdleStageShell<M>(h: Html.H<M>, active: "align" | "annotate" | "analysis") {
  return ProductShell(h, {
    active,
    workspacePath: undefined,
    showExpert: true,
    contentClass: "h-full items-center justify-center",
    right:
      active === "align"
        ? IdleAlignRailHostView(h)
        : active === "annotate"
          ? IdleAnnotateRailHostView(h)
          : idleAnalysisRail(h),
    children: StageMessage(h, noAssay(active)),
  });
}

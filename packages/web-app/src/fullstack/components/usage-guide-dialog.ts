import type { Html } from "@effect/ui/html";
import { Button } from "@lisca/ui/button";
import { Icon } from "@lisca/ui/icons";
import { ModalScrim } from "@lisca/ui/patterns";

import { PaperPipelineFigure } from "./assay-graphics";
import { ONBOARDING_WORKFLOW } from "../onboarding";

const MANUAL_URL = "https://keejkrej.github.io/lisca/";

const WORKSPACE_REGIONS = [
  {
    label: "Left rail (I–V)",
    body: "Switch between Assay, Metadata, Align, Annotate, and Analysis (Ctrl/⌘ 1–5).",
  },
  {
    label: "Center stage",
    body: "Shows the assay chooser, metadata form, microscopy viewport, ROI grid, or analysis plots.",
  },
  {
    label: "Right rail",
    body: "Holds controls and actions for the current stage (Save, Detect, Crop, Analyze).",
  },
  {
    label: "Top bar",
    body: "Click (i) anytime for stage instructions and field help, Tasks for running jobs, or Settings for updates and agents.",
  },
] as const;

export function UsageGuideDialog<M>(
  h: Html.H<M>,
  options: {
    readonly open: boolean;
    readonly onClose: M;
    readonly onStartOnboarding: M;
  },
) {
  if (!options.open) return undefined;

  return ModalScrim(h, {
    maxWidth: "xl",
    surfaceClass: "gap-0 overflow-hidden p-0",
    ariaLabelledby: "lisca-usage-guide-title",
    onDismiss: () => options.onClose,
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
                .children("In-app usage guide"),
              h.h2
                .attr("id", "lisca-usage-guide-title")
                .class("text-lg font-semibold text-foreground")
                .children("How LiSCA works"),
              h.p
                .class("text-sm text-muted-foreground")
                .children(
                  "Where controls live in the workspace, how the five stages connect, and where to click when you get stuck.",
                ),
            ),
          Button(h, {
            ariaLabel: "Close usage guide",
            size: "icon-sm",
            type: "button",
            variant: "ghost",
            onPress: options.onClose,
          }).children(Icon(h, "x")),
        ),
      h.div.class("flex max-h-[70vh] flex-col gap-5 overflow-y-auto p-5").children(
        h.section
          .class("flex flex-col gap-2.5")
          .children(
            h.h3
              .class(
                "font-mono text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground",
              )
              .children("Workspace layout"),
            h.div
              .class("grid grid-cols-1 gap-2 sm:grid-cols-2")
              .children(
                ...WORKSPACE_REGIONS.map((region) =>
                  h.div
                    .key(region.label)
                    .class("flex flex-col gap-1 border border-border bg-muted/20 p-3")
                    .children(
                      h.span.class("text-xs font-semibold text-foreground").children(region.label),
                      h.p
                        .class("text-xs leading-relaxed text-muted-foreground")
                        .children(region.body),
                    ),
                ),
              ),
          ),
        h.section.class("flex flex-col gap-2.5").children(
          h.h3
            .class(
              "font-mono text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground",
            )
            .children("Five-stage workflow"),
          PaperPipelineFigure(h),
          h.ol.class("flex flex-col gap-2").children(
            ...ONBOARDING_WORKFLOW.map((step) =>
              h.li
                .key(step.number)
                .class(
                  "grid grid-cols-[1.75rem_minmax(0,1fr)] items-start gap-2.5 border border-border bg-card px-3 py-2.5",
                )
                .children(
                  h.span
                    .class("font-mono text-xs font-semibold text-muted-foreground")
                    .children(step.number),
                  h.div
                    .class("flex flex-col gap-0.5")
                    .children(
                      h.span.class("text-xs font-semibold text-foreground").children(step.title),
                      h.p
                        .class("text-xs leading-relaxed text-muted-foreground")
                        .children(step.body),
                    ),
                ),
            ),
          ),
        ),
        h.div
          .class("flex items-start gap-2.5 border border-border bg-muted/30 px-3.5 py-3 text-xs")
          .children(
            Icon(h, "info", { class: "mt-0.5 size-4 shrink-0 text-foreground" }),
            h.p
              .class("leading-relaxed text-muted-foreground")
              .children(
                "Stuck on a setting or plot? Click the (i) button in the top bar on any stage—or the small (i) icon next to a field like Segmentation channel—to jump straight to its explanation.",
              ),
          ),
      ),
      h.div
        .class(
          "flex flex-wrap items-center justify-between gap-3 border-t border-border bg-muted/20 px-5 py-3",
        )
        .children(
          h.div.class("flex flex-wrap items-center gap-4").children(
            h.a
              .class(
                "inline-flex items-center gap-1.5 text-xs font-medium text-foreground underline-offset-4 hover:underline",
              )
              .attr("href", MANUAL_URL)
              .attr("rel", "noreferrer")
              .attr("target", "_blank")
              .children(
                h.span.children("Full documentation"),
                Icon(h, "arrow-square-out", { class: "size-3.5" }),
              ),
            Button(h, {
              size: "sm",
              type: "button",
              variant: "ghost",
              onPress: options.onStartOnboarding,
            }).children("Research-field onboarding"),
          ),
          Button(h, {
            size: "sm",
            type: "button",
            variant: "outline",
            onPress: options.onClose,
          }).children("Done"),
        ),
    ],
  });
}

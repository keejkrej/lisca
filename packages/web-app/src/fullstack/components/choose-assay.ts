import { UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { ASSAY_TYPE, type AppAssayId } from "@lisca/client/app/assay-document";
import { Icon } from "@lisca/ui/icons";
import { Button, ComingSoonTooltip } from "@lisca/ui/primitives";
import { Schema } from "effect";

import { SelectableAssay } from "../routes";

type AssayFieldId = "lnp-delivery" | "cell-killing";

const fields = [
  {
    id: "lnp-delivery",
    label: "LNP delivery",
    assays: [ASSAY_TYPE.TRANSFECTION, ASSAY_TYPE.LNP_BINDING],
  },
  {
    id: "cell-killing",
    label: "Cell killing",
    assays: [ASSAY_TYPE.KILLING_DEATH_REPORTER, ASSAY_TYPE.KILLING_ENGAGEMENT],
  },
] as const satisfies readonly {
  id: AssayFieldId;
  label: string;
  assays: readonly AppAssayId[];
}[];

const assayDetails = {
  [ASSAY_TYPE.TRANSFECTION]: ["LNP transfection", "Gene expression timeseries"],
  [ASSAY_TYPE.LNP_BINDING]: ["LNP binding", "Nanoparticle binding over time"],
  [ASSAY_TYPE.KILLING_DEATH_REPORTER]: ["Killing (death reporter)", "Cytotoxicity timeseries"],
  [ASSAY_TYPE.KILLING_ENGAGEMENT]: ["Killing (engagement)", "Engager counts"],
} as const;

const ResearchField = Schema.Literals(["lnp-delivery", "cell-killing"]);

const ChoiceMessage = UiSchema.TaggedEnum({
  SelectedField: { fieldId: ResearchField },
  SelectedAssay: { assayId: SelectableAssay },
  ComingSoonChanged: { open: Schema.Boolean },
});

export const AssayChoiceEvents = UiSchema.TaggedEnum({
  Selected: { assayId: SelectableAssay },
});

export const ChooseAssay = Html.component({
  name: "ChooseAssay",
  props: Schema.Struct({ assayId: SelectableAssay }),
  model: Schema.Struct({
    fieldId: ResearchField,
    comingSoonOpen: Schema.Boolean,
  }),
  message: ChoiceMessage,
  events: AssayChoiceEvents,
}).make({
  init: ({ props }) => ({
    fieldId:
      fields.find((field) => field.assays.some((assay) => assay === props.assayId))?.id ??
      "lnp-delivery",
    comingSoonOpen: false,
  }),
  update: {
    SelectedField: ($, { fieldId }) => $.evolve({ fieldId, comingSoonOpen: false }),
    SelectedAssay: ($, { assayId }) => $.emit(AssayChoiceEvents.Selected({ assayId })),
    ComingSoonChanged: ($, { open }) => $.evolve({ comingSoonOpen: open }),
  },
  view: (h, model) => {
    const field = model.fieldId === "lnp-delivery" ? fields[0] : fields[1];
    const choiceClass =
      "relative h-auto w-full items-center justify-start gap-3 rounded-none px-5 py-[18px] text-left";
    const idleChoiceClass = `${choiceClass} bg-card hover:bg-muted`;
    const choiceBody = (title: string, description: string, readout: string, selected = false) => [
      h.span
        .class("flex min-w-0 flex-1 flex-col items-start gap-1")
        .children(
          h.span
            .class(`text-base leading-5 ${selected ? "font-semibold" : "font-medium"}`)
            .children(title),
          h.span.class("text-sm font-normal leading-5 text-muted-foreground").children(description),
        ),
      h.span
        .class(
          "shrink-0 text-[11px] font-medium uppercase leading-[14px] tracking-[0.14em] text-muted-foreground",
        )
        .children(readout),
      selected
        ? h.span
            .attr("aria-hidden", "true")
            .attr("data-slot", "assay-selected-check")
            .class("pointer-events-none absolute right-1 top-1/2 -translate-y-1/2 text-foreground")
            .children(Icon(h, "check", { class: "size-3.5" }))
        : undefined,
    ];

    return h.div.class("flex w-full max-w-[640px] min-w-0 flex-col gap-8").children(
      h.div.class("flex w-full flex-col gap-3").children(
        h.span
          .class(
            "text-[11px] font-medium uppercase leading-4 tracking-[0.12em] text-muted-foreground",
          )
          .children("Research field"),
        h.div
          .attr("aria-label", "Research field")
          .attr("role", "group")
          .class("flex flex-wrap gap-1.5")
          .children(
            fields.map((area) => {
              const pressed = area.id === field.id;
              return Button(h, {
                size: "sm",
                type: "button",
                variant: pressed ? "selected" : "outline",
                onPress: ChoiceMessage.SelectedField({ fieldId: area.id }),
              })
                .key(area.id)
                .attr("aria-pressed", pressed ? "true" : "false")
                .children(area.label);
            }),
          ),
      ),
      h.div.class("flex w-full flex-col gap-2.5").children(
        h.span
          .class(
            "text-[11px] font-medium uppercase leading-4 tracking-[0.12em] text-muted-foreground",
          )
          .children("Assay workflow"),
        h.div
          .attr("aria-label", "Assay type")
          .attr("role", "group")
          .class("flex w-full flex-col gap-2.5")
          .children(
            field.assays.map((assayId) => {
              const selected = h.props.assayId === assayId;
              const [title, description] = assayDetails[assayId];
              return Button(h, {
                class: selected ? `${choiceClass} bg-selected-tile` : idleChoiceClass,
                type: "button",
                variant: selected ? "selected" : "outline",
                onPress: ChoiceMessage.SelectedAssay({ assayId }),
              })
                .key(assayId)
                .attr("aria-pressed", selected ? "true" : "false")
                .children(choiceBody(title, description, "Fluorescence", selected));
            }),
            field.id === "cell-killing"
              ? ComingSoonTooltip(h, {
                  key: "label-free-coming-soon",
                  class: "flex w-full",
                  open: model.comingSoonOpen,
                  onOpenChange: (open) => ChoiceMessage.ComingSoonChanged({ open }),
                  trigger: (attach) =>
                    Button(h, {
                      element: attach(h.button),
                      class: idleChoiceClass,
                      disabled: true,
                      focusableWhenDisabled: true,
                      type: "button",
                      variant: "outline",
                    }).children(
                      choiceBody("Killing (label-free)", "Cytotoxicity timeseries", "Brightfield"),
                    ),
                })
              : undefined,
          ),
      ),
      h.div
        .class("flex flex-wrap items-center justify-between gap-2 border-t border-border pt-4")
        .children(
          h.span
            .class("text-xs text-muted-foreground")
            .children("Need another single-cell readout or experimental workflow?"),
          h.div
            .class("flex flex-wrap items-center gap-2")
            .children(
              h.a
                .class(
                  "rounded-none px-2.5 py-1 text-xs font-medium text-lisca-accent-text hover:bg-muted",
                )
                .attr("href", "https://keejkrej.github.io/lisca/")
                .attr("target", "_blank")
                .attr("rel", "noopener noreferrer")
                .children("Research guide"),
              h.a
                .class(
                  "rounded-none px-2.5 py-1 text-xs font-medium text-lisca-accent-text hover:bg-muted",
                )
                .attr("href", "https://github.com/keejkrej/lisca/issues/new")
                .attr("target", "_blank")
                .attr("rel", "noopener noreferrer")
                .children("Help us improve LiSCA"),
            ),
        ),
    );
  },
});

import { UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Button } from "@lisca/ui/primitives";
import { Schema } from "effect";

import { AssayGraphic } from "./assay-graphics";
import {
  ASSAY_GUIDE,
  RESEARCH_FIELDS,
  fieldForAssay,
  type ResearchFieldId,
} from "../research-fields";
import { SelectableAssay } from "../routes";

const ResearchField = Schema.Literals(["lnp-delivery", "cell-killing"]);

const ChoiceMessage = UiSchema.TaggedEnum({
  SelectedField: { fieldId: ResearchField },
  SelectedAssay: { assayId: SelectableAssay },
});

export const AssayChoiceEvents = UiSchema.TaggedEnum({
  Selected: { assayId: SelectableAssay },
});

export const ChooseAssay = Html.component({
  name: "ChooseAssay",
  props: Schema.Struct({ assayId: SelectableAssay }),
  model: Schema.Struct({
    fieldId: ResearchField,
  }),
  message: ChoiceMessage,
  events: AssayChoiceEvents,
}).make({
  init: ({ props }) => ({
    fieldId: fieldForAssay(props.assayId).id as ResearchFieldId,
  }),
  update: {
    SelectedField: ($, { fieldId }) => $.evolve({ fieldId }),
    SelectedAssay: ($, { assayId }) => $.emit(AssayChoiceEvents.Selected({ assayId })),
  },
  view: (h, model) => {
    const field = RESEARCH_FIELDS.find((entry) => entry.id === model.fieldId) ?? RESEARCH_FIELDS[0];
    const choiceClass =
      "relative h-auto w-full items-center justify-start gap-3 rounded-none px-5 py-[18px] text-left";
    const idleChoiceClass = `${choiceClass} bg-card hover:bg-muted`;
    const choiceBody = (
      assayId: typeof SelectableAssay.Type,
      title: string,
      description: string,
      readout: string,
      selected = false,
    ) => [
      AssayGraphic(h, assayId, "hidden h-14 w-14 shrink-0 sm:block"),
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
            RESEARCH_FIELDS.map((area) => {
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
              const guide = ASSAY_GUIDE[assayId];
              return Button(h, {
                class: selected ? `${choiceClass} bg-selected-tile` : idleChoiceClass,
                type: "button",
                variant: selected ? "selected" : "outline",
                onPress: ChoiceMessage.SelectedAssay({ assayId }),
              })
                .key(assayId)
                .attr("aria-pressed", selected ? "true" : "false")
                .children(
                  choiceBody(assayId, guide.title, guide.summary, "Fluorescence", selected),
                );
            }),
          ),
      ),
    );
  },
});

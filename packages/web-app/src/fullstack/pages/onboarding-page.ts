import { Command, Router, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Button } from "@lisca/ui/primitives";
import { Schema } from "effect";

import {
  AssayGraphic,
  AssayShowcase,
  FieldGraphic,
  PaperWorkflowFigure,
} from "../components/assay-graphics";
import {
  ONBOARDING_STEPS,
  ONBOARDING_STEP_LABELS,
  nextOnboardingStep,
  previousOnboardingStep,
  writeOnboardingCompleted,
  type OnboardingStep,
} from "../onboarding";
import {
  ASSAY_GUIDE,
  COMPANION_PAPER,
  RESEARCH_FIELDS,
  assaysForField,
  type ResearchFieldId,
} from "../research-fields";
import { FullstackRoute, SelectableAssay } from "../routes";

const OnboardingStepSchema = Schema.Literals(["field", "assays", "paper"]);
const ResearchFieldSchema = Schema.Literals(["lnp-delivery", "cell-killing"]);

const OnboardingMessage = UiSchema.TaggedEnum({
  SelectedStep: { step: OnboardingStepSchema },
  SelectedField: { fieldId: ResearchFieldSchema },
  SelectedAssay: { assayId: SelectableAssay },
  Continued: {},
  Backed: {},
  Finished: {},
  UseAssay: {},
  ResetPreview: {},
});

const stepMeta: Record<
  OnboardingStep,
  {
    readonly eyebrow: string;
    readonly title: string;
    readonly lead: string;
    readonly action: string;
  }
> = {
  field: {
    eyebrow: "Step 1 of 3 · Research field",
    title: "What biology are you imaging?",
    lead: "Pick your research area so LiSCA shows the single-cell micropattern assays built for your experiment.",
    action: "See assays",
  },
  assays: {
    eyebrow: "Step 2 of 3 · Assays & readouts",
    title: "Choose an assay to see what LiSCA measures",
    lead: "Each workflow takes your time-lapse microscopy on micropattern arrays and returns per-cell traces, tables, and plots.",
    action: "Continue",
  },
  paper: {
    eyebrow: "Step 3 of 3 · Companion paper",
    title: "Read & cite LiSCA",
    lead: "If LiSCA helps with your analysis or figures, please cite the companion manuscript. You can start your first workspace right away.",
    action: "Open Assay chooser",
  },
};

const finishToAssay = (preview: boolean) => {
  if (!preview) writeOnboardingCompleted(true);
  return Router.push(FullstackRoute, FullstackRoute.Workspace({ search: {} })).pipe(Command.asNoop);
};

const finishToSelectedAssay = (preview: boolean, assayId: typeof SelectableAssay.Type) => {
  if (!preview) writeOnboardingCompleted(true);
  return Router.push(FullstackRoute, FullstackRoute.Metadata({ search: { assay: assayId } })).pipe(
    Command.asNoop,
  );
};

function specCard<M>(h: Html.H<M>, label: string, body: string) {
  return h.div
    .class("flex flex-col gap-1.5 border border-border bg-card px-4 py-3")
    .children(
      h.span
        .class("text-[10px] font-medium uppercase tracking-[0.14em] text-muted-foreground")
        .children(label),
      h.p.class("text-xs leading-5 text-foreground/90").children(body),
    );
}

/**
 * Full-screen graphical onboarding tour (`field → assays → paper`).
 *
 * Renders outside the 5-stage AppShell chrome so step numbers are never duplicated
 * across top/left/right panels. Pass `preview` for inspect mode (`/onboarding?preview=field`)
 * which lets you jump steps without setting `lisca-onboarding-completed-v2`.
 */
export const OnboardingPage = Html.component({
  name: "OnboardingPage",
  props: Schema.Struct({
    preview: Schema.optional(OnboardingStepSchema),
  }),
  model: Schema.Struct({
    step: OnboardingStepSchema,
    fieldId: Schema.NullOr(ResearchFieldSchema),
    assayId: Schema.NullOr(SelectableAssay),
  }),
  message: OnboardingMessage,
}).make({
  init: ({ props }) => {
    const step = props.preview ?? "field";
    const defaultField: ResearchFieldId = "lnp-delivery";
    const defaultAssay = assaysForField(defaultField)[0] ?? null;
    return {
      step,
      fieldId: defaultField,
      assayId: defaultAssay,
    };
  },
  update: {
    SelectedStep: ($, { step }) => {
      const fieldId = $.model.fieldId ?? "lnp-delivery";
      const assayId = $.model.assayId ?? assaysForField(fieldId)[0] ?? null;
      return $.evolve({ step, fieldId, assayId });
    },
    SelectedField: ($, { fieldId }) => {
      const assays = assaysForField(fieldId);
      const keepAssay = $.model.assayId !== null && assays.includes($.model.assayId);
      return $.evolve({
        fieldId,
        assayId: keepAssay ? $.model.assayId : (assays[0] ?? null),
      });
    },
    SelectedAssay: ($, { assayId }) => $.evolve({ assayId }),
    Continued: ($) => {
      const next = nextOnboardingStep($.model.step);
      if (next === null) return $.run(finishToAssay($.props.preview !== undefined));
      if (next === "assays") {
        const fieldId = $.model.fieldId ?? "lnp-delivery";
        const assays = assaysForField(fieldId);
        const assayId =
          $.model.assayId !== null && assays.includes($.model.assayId)
            ? $.model.assayId
            : (assays[0] ?? null);
        return $.evolve({ step: next, fieldId, assayId });
      }
      return $.evolve({ step: next });
    },
    Backed: ($) => {
      const prev = previousOnboardingStep($.model.step);
      return prev === null ? $.model : $.evolve({ step: prev });
    },
    Finished: ($) => $.run(finishToAssay($.props.preview !== undefined)),
    UseAssay: ($) => {
      const assayId = $.model.assayId;
      return assayId === null
        ? $.run(finishToAssay($.props.preview !== undefined))
        : $.run(finishToSelectedAssay($.props.preview !== undefined, assayId));
    },
    ResetPreview: ($) =>
      $.evolve({
        step: "field",
        fieldId: "lnp-delivery",
        assayId: assaysForField("lnp-delivery")[0] ?? null,
      }),
  },
  view: (h, model) => {
    const preview = h.props.preview !== undefined;
    const stepIndex = ONBOARDING_STEPS.indexOf(model.step);
    const copy = stepMeta[model.step];
    const canBack = stepIndex > 0;
    const isLast = stepIndex === ONBOARDING_STEPS.length - 1;
    const field =
      model.fieldId === null
        ? RESEARCH_FIELDS[0]
        : (RESEARCH_FIELDS.find((entry) => entry.id === model.fieldId) ?? RESEARCH_FIELDS[0]);
    const activeAssayId = model.assayId ?? field.assays[0];
    const assayGuide = ASSAY_GUIDE[activeAssayId];
    const primaryAction = isLast ? OnboardingMessage.Finished() : OnboardingMessage.Continued();

    const renderStepContent = () => {
      if (model.step === "field") {
        return h.div.class("flex flex-col gap-6").children(
          h.div
            .attr("aria-label", "Choose field")
            .attr("role", "group")
            .class("grid w-full grid-cols-1 gap-4 sm:grid-cols-2")
            .children(
              ...RESEARCH_FIELDS.map((entry) => {
                const selected = field.id === entry.id;
                return Button(h, {
                  class:
                    "h-auto w-full flex-col items-stretch justify-start gap-3 whitespace-normal rounded-none p-5 text-left",
                  size: "sm",
                  type: "button",
                  variant: selected ? "selected" : "outline",
                  onPress: OnboardingMessage.SelectedField({ fieldId: entry.id }),
                })
                  .key(entry.id)
                  .attr("aria-pressed", selected ? "true" : "false")
                  .children(
                    FieldGraphic(h, entry.id, "h-36 w-full"),
                    h.span
                      .class("flex flex-col gap-1")
                      .children(
                        h.span
                          .class(
                            `text-base leading-5 ${selected ? "font-semibold" : "font-medium"}`,
                          )
                          .children(entry.label),
                        h.span
                          .class("text-xs font-normal leading-5 text-muted-foreground")
                          .children(entry.lead),
                      ),
                    h.span
                      .class("flex flex-wrap gap-1.5 pt-1")
                      .children(
                        ...entry.assays.map((assayId) =>
                          h.span
                            .key(assayId)
                            .class(
                              "border border-border bg-muted/50 px-2 py-0.5 text-[10px] font-medium text-muted-foreground",
                            )
                            .children(ASSAY_GUIDE[assayId].title),
                        ),
                      ),
                  );
              }),
            ),
          h.div
            .class("grid grid-cols-1 gap-3 sm:grid-cols-2")
            .children(
              specCard(h, "Scientific question", field.question),
              specCard(h, "Typical experiment", field.experiment),
            ),
        );
      }

      if (model.step === "assays") {
        return h.div.class("flex flex-col gap-6").children(
          h.div
            .attr("aria-label", `${field.label} assays`)
            .attr("role", "group")
            .class("grid w-full grid-cols-1 gap-4 sm:grid-cols-2")
            .children(
              ...field.assays.map((assayId) => {
                const guide = ASSAY_GUIDE[assayId];
                const selected = activeAssayId === assayId;
                return Button(h, {
                  class:
                    "h-auto w-full items-center justify-start gap-3.5 whitespace-normal rounded-none p-3.5 text-left",
                  size: "sm",
                  type: "button",
                  variant: selected ? "selected" : "outline",
                  onPress: OnboardingMessage.SelectedAssay({ assayId }),
                })
                  .key(assayId)
                  .attr("aria-pressed", selected ? "true" : "false")
                  .children(
                    AssayGraphic(h, assayId, "h-14 w-14 shrink-0"),
                    h.span
                      .class("flex min-w-0 flex-1 flex-col gap-0.5")
                      .children(
                        h.span
                          .class(
                            `text-[15px] leading-5 ${selected ? "font-semibold" : "font-medium"}`,
                          )
                          .children(guide.title),
                        h.span
                          .class("text-xs font-normal leading-5 text-muted-foreground")
                          .children(guide.summary),
                      ),
                  );
              }),
            ),
          h.div
            .class("flex flex-col gap-3.5 border border-border bg-muted/20 p-4")
            .children(
              h.div
                .class("flex flex-wrap items-baseline justify-between gap-2")
                .children(
                  h.span.class("text-sm font-semibold text-foreground").children(assayGuide.title),
                  h.span
                    .class(
                      "font-mono text-[10px] uppercase tracking-[0.14em] text-muted-foreground",
                    )
                    .children(assayGuide.readout),
                ),
              h.p.class("text-xs leading-5 text-muted-foreground").children(assayGuide.question),
              AssayShowcase(h, activeAssayId),
              h.div
                .class("grid grid-cols-1 gap-2.5 sm:grid-cols-3")
                .children(
                  specCard(h, "What you image", assayGuide.experiment),
                  specCard(h, "What LiSCA measures", assayGuide.measures),
                  specCard(h, "What you get back", assayGuide.outputs),
                ),
            ),
        );
      }

      return h.div
        .class("flex flex-col gap-5")
        .children(
          PaperWorkflowFigure(h),
          h.div
            .class("flex flex-col gap-2.5 border border-border bg-card px-5 py-5")
            .children(
              h.span
                .class(
                  "font-mono text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground",
                )
                .children(COMPANION_PAPER.venue),
              h.span
                .class("text-lg font-semibold leading-6 text-foreground")
                .children(COMPANION_PAPER.title),
              h.p.class("text-sm leading-6 text-muted-foreground").children(COMPANION_PAPER.note),
              COMPANION_PAPER.url === null
                ? h.span
                    .class(
                      "mt-1 self-start border border-border bg-muted/50 px-2.5 py-1 font-mono text-[10px] font-medium uppercase tracking-[0.14em] text-muted-foreground",
                    )
                    .children("bioRxiv preprint forthcoming")
                : h.a
                    .class(
                      "mt-1 self-start text-sm font-medium text-lisca-accent-text hover:underline",
                    )
                    .attr("href", COMPANION_PAPER.url)
                    .attr("target", "_blank")
                    .attr("rel", "noopener noreferrer")
                    .children("Read preprint on bioRxiv"),
            ),
          h.div
            .class("grid grid-cols-1 gap-3 sm:grid-cols-2")
            .children(
              specCard(
                h,
                "Selected workflow",
                `${assayGuide.title} (${field.label}). Click "Start ${assayGuide.title}" below to jump straight to Metadata.`,
              ),
              specCard(
                h,
                "Need help anytime?",
                "Click the (i) icon in the top bar on any stage for step instructions and field definitions, or open Usage guide on the Assay page.",
              ),
            ),
        );
    };

    return h.div
      .attr("data-testid", "onboarding-page")
      .attr("data-onboarding-step", model.step)
      .attr("data-onboarding-field", field.id)
      .attr("data-onboarding-assay", activeAssayId)
      .class("flex min-h-full w-full flex-col bg-stage text-foreground")
      .children(
        h.header
          .class(
            "flex h-14 shrink-0 items-center justify-between gap-4 border-b border-border bg-background/80 px-6",
          )
          .children(
            h.div
              .class("flex items-center gap-3")
              .children(
                h.span
                  .class("font-mono text-sm font-semibold tracking-[0.14em] text-foreground")
                  .children("LiSCA"),
                preview
                  ? h.span
                      .class(
                        "border border-border bg-muted px-2 py-0.5 font-mono text-[10px] uppercase tracking-[0.12em] text-muted-foreground",
                      )
                      .children("Onboarding preview")
                  : undefined,
              ),
            h.nav
              .attr("aria-label", "Onboarding steps")
              .class("flex items-center gap-1")
              .children(
                ...ONBOARDING_STEPS.map((step, index) =>
                  Button(h, {
                    size: "sm",
                    type: "button",
                    variant: model.step === step ? "selected" : "ghost",
                    onPress: OnboardingMessage.SelectedStep({ step }),
                  })
                    .key(step)
                    .attr("aria-current", model.step === step ? "step" : undefined)
                    .children(`${index + 1}. ${ONBOARDING_STEP_LABELS[step]}`),
                ),
              ),
            h.div.class("flex items-center gap-2").children(
              preview
                ? Button(h, {
                    size: "sm",
                    type: "button",
                    variant: "outline",
                    onPress: OnboardingMessage.ResetPreview(),
                  }).children("Reset")
                : undefined,
              Button(h, {
                size: "sm",
                type: "button",
                variant: "ghost",
                onPress: OnboardingMessage.Finished(),
              }).children(preview ? "Exit preview" : "Skip"),
            ),
          ),
        h.main
          .class("flex flex-1 flex-col items-center justify-center overflow-y-auto px-6 py-10")
          .children(
            h.div.class("flex w-full max-w-[760px] flex-col gap-7").children(
              h.div
                .class("flex flex-col gap-2 text-center")
                .children(
                  h.p
                    .class(
                      "font-mono text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground",
                    )
                    .children(copy.eyebrow),
                  h.h1
                    .class("text-3xl font-semibold leading-9 tracking-[-0.02em] text-foreground")
                    .children(copy.title),
                  h.p
                    .class("mx-auto max-w-xl text-sm leading-6 text-muted-foreground")
                    .children(copy.lead),
                ),
              renderStepContent(),
              h.div
                .class(
                  "flex flex-wrap items-center justify-between gap-3 border-t border-border pt-5",
                )
                .children(
                  Button(h, {
                    disabled: !canBack,
                    size: "sm",
                    type: "button",
                    variant: "outline",
                    onPress: OnboardingMessage.Backed(),
                  }).children("Back"),
                  h.div.class("flex flex-wrap items-center gap-2").children(
                    isLast
                      ? [
                          Button(h, {
                            size: "sm",
                            type: "button",
                            variant: "outline",
                            onPress: OnboardingMessage.Finished(),
                          }).children(copy.action),
                          Button(h, {
                            size: "sm",
                            type: "button",
                            onPress: OnboardingMessage.UseAssay(),
                          }).children(`Start ${assayGuide.title}`),
                        ]
                      : Button(h, {
                          size: "sm",
                          type: "button",
                          onPress: primaryAction,
                        }).children(copy.action),
                  ),
                ),
            ),
          ),
      );
  },
});

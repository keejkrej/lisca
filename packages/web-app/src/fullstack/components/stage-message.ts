import { Command, Router, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Button } from "@lisca/ui/button";
import { Schema } from "effect";
import { FullstackRoute } from "../routes";

const destinations = {
  Metadata: FullstackRoute.Metadata,
  Align: FullstackRoute.Align,
  Annotate: FullstackRoute.Annotate,
};

const StageActionMessage = UiSchema.TaggedEnum({ ClickedDestination: {} });

const StageAction = Html.component({
  name: "StageAction",
  props: Schema.Struct({ route: FullstackRoute, label: Schema.String }),
  model: Schema.Struct({}),
  message: StageActionMessage,
}).make({
  init: () => ({}),
  update: {
    ClickedDestination: ($) =>
      $.run(Router.push(FullstackRoute, $.props.route).pipe(Command.asNoop)),
  },
  view: (h) =>
    Button(h, { size: "sm", onPress: StageActionMessage.ClickedDestination() }).children(
      h.props.label,
    ),
});

export type StageMessageOptions = {
  readonly title: string;
  readonly detail?: string;
  readonly action?: keyof typeof destinations;
  readonly workspacePath?: string;
};

export function StageMessage<M>(h: Html.H<M>, options: StageMessageOptions) {
  const { action, workspacePath } = options;
  return h.div
    .class(
      "flex h-full min-h-0 w-full flex-1 flex-col items-center justify-center gap-3 px-6 py-10 text-center",
    )
    .children(
      h.h2.class("font-medium text-foreground").children(options.title),
      options.detail
        ? h.p
            .class("max-w-sm text-sm leading-relaxed text-muted-foreground")
            .children(options.detail)
        : undefined,
      action
        ? StageAction(h, {
            key: action,
            props: {
              route: destinations[action]({
                search: workspacePath ? { workspace: workspacePath } : {},
              }),
              label: `Go to ${action}`,
            },
          })
        : undefined,
    );
}

export const missingData = {
  title: "Data not found",
  detail: "Check the paths in Metadata and make sure the files are still there.",
  action: "Metadata",
} as const;

export const isMissingData = (message: string) =>
  /source not found|no such file|cannot find the (?:file|path)|not a directory|file error|os error [23]\b/i.test(
    message,
  );

export const noAssay = (stage: "align" | "annotate" | "analysis"): StageMessageOptions => ({
  title: "No assay loaded",
  detail: {
    align: "Align uses the image source saved in Metadata.",
    annotate: "Annotate uses the cropped ROIs from an assay.",
    analysis: "Analysis shows the plots from an assay.",
  }[stage],
  action: "Metadata",
});

import { Command, Component, Router, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { ASSAY_TYPE } from "@lisca/client/app/assay-document";
import { HostFilePickerDialog } from "@lisca/instrument";
import { PanelSection, RailControlStack } from "@lisca/ui/patterns";
import { Button } from "@lisca/ui/primitives";
import { Effect, Option, Schema } from "effect";
import { AsyncResult } from "effect/reactivity";

import { FullstackApi } from "../api";
import { ChooseAssay } from "../components/choose-assay";
import { ProductShell } from "../components/product-shell";
import { parentPathOf } from "../metadata";
import { ReadWorkspaceOverview } from "../queries";
import { FullstackRoute, SelectableAssay } from "../routes";

const WorkspaceMessage = UiSchema.TaggedEnum({
  AssaySelected: { assayId: SelectableAssay },
  PickerChanged: { open: Schema.Boolean },
  PickedAssay: { path: Schema.String },
  OpenedAssay: { workspacePath: Schema.String },
  OpenFailed: { reason: Schema.String },
  NewAssay: { assayId: SelectableAssay },
});

class OpenAssay extends Command.Service<OpenAssay>()("OpenFullstackAssay", {
  args: { path: Schema.String },
  success: WorkspaceMessage,
}) {
  static readonly layer = this.toLayer(
    Effect.map(FullstackApi, (host) => ({ path }: { readonly path: string }) => {
      const workspacePath = parentPathOf(path);
      if (workspacePath === null || path.split(/[\\/]/).at(-1) !== "assay.json") {
        return Effect.succeed(
          WorkspaceMessage.OpenFailed({ reason: "Choose an assay.json file." }),
        );
      }

      return host.readAssayDocument(workspacePath).pipe(
        Effect.match({
          onFailure: (failure) => WorkspaceMessage.OpenFailed({ reason: failure.reason }),
          onSuccess: (document) =>
            document.json.trim() === ""
              ? WorkspaceMessage.OpenFailed({
                  reason: "The workspace does not contain assay.json.",
                })
              : WorkspaceMessage.OpenedAssay({ workspacePath }),
        }),
      );
    }),
  );
}

export const WorkspacePageNoDeps = Html.component({
  name: "WorkspacePage",
  props: Schema.Struct({ workspacePath: Schema.NullOr(Schema.String) }),
  model: Schema.Struct({
    selectedAssay: Schema.NullOr(SelectableAssay),
    pickerOpen: Schema.Boolean,
    opening: Schema.Boolean,
    error: Schema.NullOr(Schema.String),
  }),
  message: WorkspaceMessage,
  queries: {
    report: {
      query: ReadWorkspaceOverview,
      args: ({ props }) =>
        props.workspacePath === null ? undefined : { workspacePath: props.workspacePath },
    },
  },
}).make({
  init: () => ({ selectedAssay: null, pickerOpen: false, opening: false, error: null }),
  update: {
    AssaySelected: ($, { assayId }) => $.evolve({ selectedAssay: assayId }),
    PickerChanged: ($, { open }) => $.evolve({ pickerOpen: open }),
    PickedAssay: ($, { path }) =>
      $.evolve({ pickerOpen: false, opening: true, error: null }).run(OpenAssay.make({ path })),
    OpenedAssay: ($, { workspacePath }) =>
      $.evolve({ opening: false }).run(
        Router.push(
          FullstackRoute,
          FullstackRoute.Metadata({ search: { workspace: workspacePath } }),
        ).pipe(Command.asNoop),
      ),
    OpenFailed: ($, { reason }) => $.evolve({ opening: false, error: reason }),
    NewAssay: ($, { assayId }) =>
      $.run(
        Router.push(FullstackRoute, FullstackRoute.Metadata({ search: { assay: assayId } })).pipe(
          Command.asNoop,
        ),
      ),
  },
  view: (h, model) => {
    const currentAssay = AsyncResult.match(h.queries.report, {
      onInitial: () => null,
      onFailure: () => null,
      onSuccess: ({ value }) => value.assayType,
    });
    const selected =
      model.selectedAssay ??
      SelectableAssay.literals.find((id) => id === currentAssay) ??
      ASSAY_TYPE.TRANSFECTION;
    const workspaceStatus =
      h.props.workspacePath === null
        ? undefined
        : AsyncResult.match(h.queries.report, {
            onInitial: () => h.p.class("text-muted-foreground").children("Reading workspace…"),
            onFailure: (failure) =>
              h.p
                .class("text-destructive")
                .attr("role", "alert")
                .attr("data-testid", "workspace-error")
                .children(
                  Option.match(AsyncResult.error(failure), {
                    onNone: () => "This workspace could not be read.",
                    onSome: (error) => error.reason,
                  }),
                ),
            onSuccess: ({ value }) =>
              value.assayError === null
                ? undefined
                : h.p
                    .class("text-destructive")
                    .attr("role", "alert")
                    .attr("data-testid", "assay-warning")
                    .children("assay.json is incomplete. ", value.assayError),
          });

    return h.div.class("contents").children(
      ProductShell(h, {
        active: "workspace",
        workspacePath: h.props.workspacePath ?? undefined,
        contentClass: "max-w-[52rem] items-center justify-center px-4 py-6 md:px-12 md:py-10",
        right: PanelSection(h, {
          key: "assay-actions",
          appearance: "rail",
          title: "Action",
          children: RailControlStack(h).children(
            Button(h, {
              ariaLabel: "Open existing assay",
              class: "relative w-full justify-center",
              disabled: model.opening || model.pickerOpen,
              size: "sm",
              type: "button",
              variant: "outline",
              onPress: WorkspaceMessage.PickerChanged({ open: true }),
            }).children(model.opening ? "Opening…" : "Open"),
            Button(h, {
              class: "relative w-full justify-center",
              disabled: model.opening,
              size: "sm",
              type: "button",
              onPress: WorkspaceMessage.NewAssay({ assayId: selected }),
            }).children("New"),
            workspaceStatus,
          ),
        }),
        children: [
          model.error === null
            ? undefined
            : h.p
                .class("mb-4 text-sm text-destructive")
                .attr("role", "alert")
                .children(model.error),
          ChooseAssay(h, {
            key: `choose-assay:${currentAssay ?? ""}`,
            props: { assayId: selected },
            onEmit: { Selected: (selection) => WorkspaceMessage.AssaySelected(selection) },
          }),
        ],
      }),
      HostFilePickerDialog(h, {
        key: "assay-file-picker",
        description: "Choose a saved assay.json to resume.",
        mode: "assay_json_file",
        open: model.pickerOpen,
        title: "Open existing assay",
        onOpenChange: (open) => WorkspaceMessage.PickerChanged({ open }),
        onPickDirectory: () => WorkspaceMessage.PickerChanged({ open: false }),
        onPickFile: (path) => WorkspaceMessage.PickedAssay({ path }),
      }),
    );
  },
});

export const WorkspacePage = WorkspacePageNoDeps.pipe(
  Component.provide([ReadWorkspaceOverview.layer, OpenAssay.layer]),
);

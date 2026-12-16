import { Command, Component, Router, Subscription, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { ASSAY_TYPE } from "@lisca/client/app/assay-document";
import { HostFilePickerDialog } from "@lisca/instrument";
import { PanelSection, RailControlStack, RailSectionStack } from "@lisca/ui/patterns";
import { Button } from "@lisca/ui/primitives";
import { Effect, Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import { FullstackApi } from "../api";
import { stageShortcuts } from "../stage-shortcuts";
import { ChooseAssay } from "../components/choose-assay";
import { ProductShell } from "../components/product-shell";
import { UsageGuideDialog } from "../components/usage-guide-dialog";
import { parentPathOf } from "../metadata";
import { readOnboardingCompleted } from "../onboarding";
import { ReadWorkspaceOverview } from "../queries";
import { FullstackRoute, SelectableAssay } from "../routes";

const WorkspaceMessage = UiSchema.TaggedEnum({
  AssaySelected: { assayId: SelectableAssay },
  PickerChanged: { open: Schema.Boolean },
  PickedAssay: { path: Schema.String },
  OpenedAssay: { workspacePath: Schema.String },
  OpenFailed: { reason: Schema.String },
  NewAssay: {},
  OpenOnboarding: {},
  UsageGuideChanged: { open: Schema.Boolean },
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
    usageGuideOpen: Schema.Boolean,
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
  init: () => ({
    selectedAssay: null,
    pickerOpen: false,
    usageGuideOpen: false,
    opening: false,
    error: null,
  }),
  subscriptions: ({ props, model }) => [
    stageShortcuts<typeof WorkspaceMessage.Type>(
      {
        o: WorkspaceMessage.PickerChanged({ open: true }),
        n: WorkspaceMessage.NewAssay(),
      },
      !model.opening && !model.pickerOpen && !model.usageGuideOpen,
    ),
    ...(props.workspacePath === null
      ? [
          Subscription.make("workspace-first-launch-onboarding", "check", () =>
            typeof window !== "undefined" &&
            window.location.pathname === "/assay" &&
            !readOnboardingCompleted()
              ? Stream.make(WorkspaceMessage.OpenOnboarding())
              : Stream.empty,
          ),
        ]
      : []),
  ],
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
    NewAssay: ($) => {
      const current = Option.getOrNull(AsyncResult.value($.queries.report))?.assayType;
      const assayId =
        $.model.selectedAssay ??
        SelectableAssay.literals.find((id) => id === current) ??
        ASSAY_TYPE.TRANSFECTION;
      return $.run(
        Router.push(FullstackRoute, FullstackRoute.Metadata({ search: { assay: assayId } })).pipe(
          Command.asNoop,
        ),
      );
    },
    OpenOnboarding: ($) =>
      $.evolve({ usageGuideOpen: false }).run(
        Router.push(FullstackRoute, FullstackRoute.Onboarding({ search: {} })).pipe(Command.asNoop),
      ),
    UsageGuideChanged: ($, { open }) => $.evolve({ usageGuideOpen: open }),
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
        right: RailSectionStack(h).children(
          PanelSection(h, {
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
                onPress: WorkspaceMessage.NewAssay(),
              }).children("New"),
            ),
          }),
        ),
        children: [
          model.error === null
            ? undefined
            : h.p
                .class("mb-4 text-sm text-destructive")
                .attr("role", "alert")
                .children(model.error),
          workspaceStatus,
          ChooseAssay(h, {
            key: `choose-assay:${currentAssay ?? ""}`,
            props: { assayId: selected },
            onEmit: { Selected: (selection) => WorkspaceMessage.AssaySelected(selection) },
          }),
          PanelSection(h, {
            key: "assay-resources",
            appearance: "framed",
            title: "Resources",
            description: "Need another single-cell readout or experimental workflow?",
            children: h.div.class("grid grid-cols-2 gap-2 sm:grid-cols-4").children(
              Button(h, {
                class: "w-full justify-center",
                disabled: model.opening,
                size: "sm",
                type: "button",
                variant: "outline",
                onPress: WorkspaceMessage.OpenOnboarding(),
              })
                .attr("data-testid", "assay-getting-started")
                .children("Getting started"),
              Button(h, {
                class: "w-full justify-center",
                disabled: model.opening,
                size: "sm",
                type: "button",
                variant: "outline",
                onPress: WorkspaceMessage.UsageGuideChanged({ open: true }),
              })
                .attr("data-testid", "assay-usage-guide")
                .children("Usage guide"),
              h.a
                .class(
                  "flex h-8 w-full items-center justify-center rounded-none border border-border px-2.5 text-xs font-medium text-foreground hover:bg-muted",
                )
                .attr("href", "https://keejkrej.github.io/lisca/")
                .attr("target", "_blank")
                .attr("rel", "noopener noreferrer")
                .children("Full documentation"),
              h.a
                .class(
                  "flex h-8 w-full items-center justify-center rounded-none border border-border px-2.5 text-xs font-medium text-foreground hover:bg-muted",
                )
                .attr("href", "https://github.com/keejkrej/lisca/issues/new")
                .attr("target", "_blank")
                .attr("rel", "noopener noreferrer")
                .children("Help us improve LiSCA"),
            ),
          }),
        ],
      }),
      UsageGuideDialog(h, {
        open: model.usageGuideOpen,
        onClose: WorkspaceMessage.UsageGuideChanged({ open: false }),
        onStartOnboarding: WorkspaceMessage.OpenOnboarding(),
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

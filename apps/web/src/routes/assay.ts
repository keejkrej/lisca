import { Command, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { forgetAppAssay } from "@lisca/client/app/wizard-memory";
import { CanvasToastStack, HostFilePickerDialog } from "@lisca/instrument";
import { AppShell } from "@lisca/ui/shell";
import { Effect, Schema } from "effect";

import { ChooseAssay } from "../components/choose-assay";
import { AppAssayActions } from "../components/app-assay-dock";
import { AppLeft } from "../components/app-left";
import {
  shouldGuardReplaceDocument,
  AppReplaceDocumentGuard,
} from "../components/app-replace-document-guard";
import { AppRightPanel } from "../components/app-right-panel";
import { AppTopBar } from "../components/app-top-bar";
import { useAppMemoryRecent } from "../hooks/use-app-memory-recent";
import { AppNavigationMessage, AppNavigationProvider } from "../navigation/app-router";
import { setAppAtom, appRegistry } from "../state/app-registry";
import { getActiveAppSession } from "../state/app-session-context";
import { appWizardActions, appWizardAtom } from "../state/app-store";
import { recordAppAssayMemory } from "../utils/app-memory";

const PendingReplaceSchema = Schema.NullOr(
  Schema.Union([
    Schema.Struct({ kind: Schema.Literal("new") }),
    Schema.Struct({ kind: Schema.Literal("open"), path: Schema.String }),
  ]),
);

const AssayPageMsg = UiSchema.TaggedEnum({
  OpenGuide: {},
  OpenFeedback: {},
  NewAssayRequested: {},
  OpenAssayPicker: {},
  PickerOpenChanged: { open: Schema.Boolean },
  PickAssayPath: { path: Schema.String },
  RemoveRecent: { path: Schema.String },
  ReplaceConfirmed: {},
  ReplaceCancelled: {},
  OpenAssaySucceeded: {},
  OpenAssayFailed: { error: Schema.String },
});

const OpenAssayCommand = Command.make(
  "AppAssayPageOpenAssay",
  { args: { path: Schema.String } },
  ({ path }) =>
    Effect.tryPromise({
      try: async () => {
        const assayJson = await getActiveAppSession().openAssay(path);
        recordAppAssayMemory(path, assayJson);
      },
      catch: (cause) =>
        cause instanceof Error
          ? cause.message
          : "Could not open assay.json. Check the file and try again.",
    }).pipe(
      Effect.as(AssayPageMsg.OpenAssaySucceeded()),
      Effect.catch((error) => Effect.succeed(AssayPageMsg.OpenAssayFailed({ error }))),
    ),
);

function startNewAssay(): void {
  const currentAssayId = appRegistry.get(appWizardAtom).assayId;
  appWizardActions.newAssay((update) => setAppAtom(appWizardAtom, update), currentAssayId);
}

export const AssayPage = Html.component({
  name: "AssayPage",
  props: Schema.Struct({}),
  model: Schema.Struct({
    openingAssay: Schema.Boolean,
    assayPickerOpen: Schema.Boolean,
    openAssayError: Schema.NullOr(Schema.String),
    recentRevision: Schema.Number,
    pendingReplace: PendingReplaceSchema,
  }),
  message: AssayPageMsg,
  restore: (model) => ({
    ...model,
    openingAssay: false,
    assayPickerOpen: false,
    pendingReplace: null,
  }),
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({
    openingAssay: false,
    assayPickerOpen: false,
    openAssayError: null,
    recentRevision: 0,
    pendingReplace: null,
  }),
  update: {
    OpenGuide: ($) =>
      $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to: "/onboarding" })),
    OpenFeedback: ($) =>
      $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to: "/help-us" })),
    NewAssayRequested: ($) => {
      if (shouldGuardReplaceDocument()) {
        return $.evolve({ pendingReplace: { kind: "new" as const } });
      }
      startNewAssay();
      return $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to: "/metadata" }));
    },
    OpenAssayPicker: ($) => $.evolve({ assayPickerOpen: true }),
    PickerOpenChanged: ($, { open }) => $.evolve({ assayPickerOpen: open }),
    PickAssayPath: ($, { path }) => {
      if (shouldGuardReplaceDocument()) {
        return $.evolve({
          assayPickerOpen: false,
          pendingReplace: { kind: "open" as const, path },
        });
      }
      return $.evolve({
        assayPickerOpen: false,
        openingAssay: true,
        openAssayError: null,
      }).run(OpenAssayCommand.make({ path }));
    },
    RemoveRecent: ($, { path }) => {
      forgetAppAssay(path);
      return $.evolve({ recentRevision: (r) => r + 1 });
    },
    ReplaceConfirmed: ($) => {
      const pending = $.model.pendingReplace;
      if (!pending) return $.model;
      if (pending.kind === "new") {
        startNewAssay();
        return $.evolve({ pendingReplace: null }).send(
          AppNavigationProvider,
          AppNavigationMessage.Navigate({ to: "/metadata" }),
        );
      }
      return $.evolve({
        pendingReplace: null,
        assayPickerOpen: false,
        openingAssay: true,
        openAssayError: null,
      }).run(OpenAssayCommand.make({ path: pending.path }));
    },
    ReplaceCancelled: ($) => $.evolve({ pendingReplace: null }),
    OpenAssaySucceeded: ($) =>
      $.evolve({ openingAssay: false, openAssayError: null }).send(
        AppNavigationProvider,
        AppNavigationMessage.Navigate({ to: "/metadata" }),
      ),
    OpenAssayFailed: ($, { error }) => $.evolve({ openingAssay: false, openAssayError: error }),
  },
  view: (h, model) => {
    void model.recentRevision;
    const assayRecent = useAppMemoryRecent("assay", model.assayPickerOpen);

    return h.div.class("contents").children(
      AppShell(h, {
        key: "assay-shell",
        left: AppLeft(h),
        leftWidthClass: "w-rail",
        topBar: AppTopBar(h),
        main: [
          CanvasToastStack(h, {
            messages: model.openAssayError
              ? [{ text: model.openAssayError, tone: "error" as const }]
              : [],
          }),
          AppShell.MainScroll(h, {
            key: "assay-scroll",
            contentClass: "max-w-[52rem] items-center justify-center px-4 py-6 md:px-12 md:py-10",
            children: ChooseAssay(h, {
              key: "choose-assay",
              onOpenFeedback: AssayPageMsg.OpenFeedback(),
              onOpenGuide: AssayPageMsg.OpenGuide(),
            }),
          }),
        ],
        right: AppRightPanel(h, {
          children: AppAssayActions(h, {
            key: "assay-actions",
            assayPickerOpen: model.assayPickerOpen,
            openingAssay: model.openingAssay,
            onNewAssay: AssayPageMsg.NewAssayRequested(),
            onOpenAssay: AssayPageMsg.OpenAssayPicker(),
          }),
        }),
        rightWidthClass: "w-rail",
      }),
      HostFilePickerDialog(h, {
        key: "assay-file-picker",
        description: "Choose a saved assay.json to resume.",
        mode: "assay_json_file",
        open: model.assayPickerOpen,
        recentItems: assayRecent.assays.map((entry) => ({
          path: entry.path,
          label: entry.assayLabel,
        })),
        title: "Open existing assay",
        onOpenChange: (open) => AssayPageMsg.PickerOpenChanged({ open }),
        onPickDirectory: () => AssayPageMsg.PickerOpenChanged({ open: false }),
        onPickFile: (path) => AssayPageMsg.PickAssayPath({ path }),
        onPickRecent: (path) => AssayPageMsg.PickAssayPath({ path }),
        onRemoveRecent: (path) => AssayPageMsg.RemoveRecent({ path }),
      }),
      AppReplaceDocumentGuard(h, {
        key: "assay-replace-guard",
        open: model.pendingReplace !== null,
        onConfirm: AssayPageMsg.ReplaceConfirmed(),
        onCancel: AssayPageMsg.ReplaceCancelled(),
      }),
    );
  },
});

import { Command, UiSchema, View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Effect, Schema } from "effect";

import {
  shouldGuardMetadataLeave,
  AppNavigationMessage,
  AppNavigationProvider,
} from "../navigation/app-router";
import { getAppAssayWorkspacePath, saveAppAssay } from "../state/use-app-assay-save";
import { AssayOverwriteConfirmModal } from "./assay-overwrite-confirm-modal";
import { AssaySaveConfirmModal } from "./assay-save-confirm-modal";

export { shouldGuardMetadataLeave };

const SaveOutcomeSchema = Schema.Union([
  Schema.Struct({ kind: Schema.Literal("saved") }),
  Schema.Struct({ kind: Schema.Literal("needs_overwrite"), saveTo: Schema.String }),
  Schema.Struct({ kind: Schema.Literal("error"), message: Schema.String }),
  Schema.Struct({ kind: Schema.Literal("skipped") }),
]);

const LeaveGuardMsg = UiSchema.TaggedEnum({
  Cancel: {},
  Skip: {},
  Save: {},
  Overwrite: {},
  SaveFinished: { outcome: SaveOutcomeSchema },
});

const SaveBeforeLeaveCmd = Command.make(
  "AppMetadataLeaveSave",
  { args: { overwrite: Schema.Boolean } },
  ({ overwrite }) =>
    Effect.promise(() => saveAppAssay(overwrite)).pipe(
      Effect.map((outcome) => LeaveGuardMsg.SaveFinished({ outcome })),
    ),
);

const AppMetadataLeaveGuardComponent = Html.component({
  name: "AppMetadataLeaveGuard",
  props: Schema.Struct({}),
  model: Schema.Struct({
    saving: Schema.Boolean,
    saveError: Schema.NullOr(Schema.String),
    overwriteOpen: Schema.Boolean,
    saveTo: Schema.String,
  }),
  message: LeaveGuardMsg,
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({
    saving: false,
    saveError: null,
    overwriteOpen: false,
    saveTo: "",
  }),
  update: {
    Cancel: ($) =>
      $.evolve({ overwriteOpen: false, saveError: null, saving: false }).send(
        AppNavigationProvider,
        AppNavigationMessage.CancelLeave(),
      ),
    Skip: ($) =>
      $.evolve({ overwriteOpen: false, saveError: null, saving: false }).send(
        AppNavigationProvider,
        AppNavigationMessage.ProceedLeave(),
      ),
    Save: ($) => {
      if ($.model.saving) return $.model;
      return $.evolve({
        saving: true,
        saveError: null,
        saveTo: getAppAssayWorkspacePath(),
      }).run(SaveBeforeLeaveCmd.make({ overwrite: false }));
    },
    Overwrite: ($) => {
      if ($.model.saving) return $.model;
      return $.evolve({
        overwriteOpen: false,
        saving: true,
        saveError: null,
      }).run(SaveBeforeLeaveCmd.make({ overwrite: true }));
    },
    SaveFinished: ($, { outcome }) => {
      switch (outcome.kind) {
        case "saved":
          return $.evolve({
            saving: false,
            saveError: null,
            overwriteOpen: false,
          }).send(AppNavigationProvider, AppNavigationMessage.ProceedLeave());
        case "needs_overwrite":
          return $.evolve({
            saving: false,
            overwriteOpen: true,
            saveTo: outcome.saveTo,
          });
        case "error":
          return $.evolve({
            saving: false,
            saveError: outcome.message,
          });
        case "skipped":
          return $.evolve({ saving: false });
      }
    },
  },
  view: (h, model) => {
    const blocked = h.reads.nav.pendingLeaveTo !== null;
    if (!blocked) return View.text("");

    return h.div.class("contents").children(
      AssaySaveConfirmModal(h, {
        key: "leave-save-confirm",
        error: model.saveError,
        open: blocked && !model.overwriteOpen,
        saving: model.saving,
        onCancel: LeaveGuardMsg.Cancel(),
        onSave: LeaveGuardMsg.Save(),
        onSkip: LeaveGuardMsg.Skip(),
      }),
      AssayOverwriteConfirmModal(h, {
        key: "leave-overwrite-confirm",
        open: blocked && model.overwriteOpen,
        saveTo: model.saveTo || getAppAssayWorkspacePath(),
        onCancel: LeaveGuardMsg.Cancel(),
        onOverwrite: LeaveGuardMsg.Overwrite(),
      }),
    );
  },
});

export function AppMetadataLeaveGuard<M>(
  h: Html.H<M>,
  options?: { readonly key?: string | undefined },
) {
  return AppMetadataLeaveGuardComponent(h, {
    ...(options?.key !== undefined ? { key: options.key } : {}),
    props: {},
  });
}

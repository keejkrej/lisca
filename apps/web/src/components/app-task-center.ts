import { Component, UiSchema, View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  createTaskCenterGateway,
  subscribeTaskCenterTasks,
} from "@lisca/client/session/task-center";
import { TaskCenter, TaskCenterPort, type TaskCenterServiceShape } from "@lisca/instrument";
import { Effect, Layer, Schema } from "effect";

import { appClient } from "../api/app-port";
import {
  commandModifierHeld,
  commandModifierHeldSubscription,
} from "../navigation/command-modifier-held";
import { appCommandShortcutHint } from "../navigation/app-command-shortcuts";
import { appPageShortcutPlatform } from "../navigation/app-page-shortcuts";
import { AppNavigationProvider } from "../navigation/app-router";
import {
  commandShortcutKeys,
  appCommandShortcutSubscription,
} from "../navigation/use-app-command-shortcut";
import {
  clearAppTaskCenterOpen,
  appTaskCenterOpenIsHeld,
  appTaskCenterOpenScope,
  appTaskCenterOpenSubscription,
  appTaskCenterRequestedAt,
} from "./app-task-center-open";
import {
  filterAppTasks,
  appTaskCenterCopy,
  appTaskScopeForPath,
  type AppTaskScope,
} from "./app-task-scope";

const gateway = createTaskCenterGateway(appClient);

export const appTaskCenterService: TaskCenterServiceShape = {
  gateway,
  subscribe: ({ onSnapshot, onError }) =>
    subscribeTaskCenterTasks({
      gateway,
      onError,
      onSnapshot,
    }),
};

function scopedTaskCenterLayer(scope: AppTaskScope) {
  return Layer.effect(
    TaskCenterPort,
    Effect.map(TaskCenterPort, (parent) => {
      const base = parent ?? appTaskCenterService;
      return {
        gateway: base.gateway,
        subscribe: ({ onSnapshot, onError }) =>
          base.subscribe({
            onError,
            onSnapshot: (snapshot) => onSnapshot(filterAppTasks(snapshot, scope)),
          }),
      };
    }),
  );
}

const AppTaskScopeSchema = Schema.Literals(["crop", "analysis"]);

const AppTaskCenterMsg = UiSchema.TaggedEnum({
  SetOpen: { open: Schema.Boolean },
  ToggleOpen: {},
  OpenScopeChanged: { scope: Schema.NullOr(AppTaskScopeSchema) },
  ModifierHeldChanged: { held: Schema.Boolean },
});

const AppTaskCenterBase = Html.component({
  name: "AppTaskCenter",
  props: Schema.Struct({
    scope: AppTaskScopeSchema,
  }),
  model: Schema.Struct({
    open: Schema.Boolean,
    modifierHeld: Schema.Boolean,
  }),
  message: AppTaskCenterMsg,
}).make({
  init: ($) => ({
    open: appTaskCenterOpenScope() === $.props.scope,
    modifierHeld: commandModifierHeld(),
  }),
  update: {
    SetOpen: ($, { open }) => {
      if (
        !open &&
        appTaskCenterOpenScope() === $.props.scope &&
        appTaskCenterOpenIsHeld(appTaskCenterRequestedAt(), Date.now())
      ) {
        return $.evolve({ open: true });
      }
      if (!open && appTaskCenterOpenScope() === $.props.scope) {
        clearAppTaskCenterOpen();
      }
      return $.evolve({ open });
    },
    ToggleOpen: ($) => {
      if ($.model.open && appTaskCenterOpenScope() === $.props.scope) {
        clearAppTaskCenterOpen();
      }
      return $.evolve({ open: (current) => !current });
    },
    OpenScopeChanged: ($, { scope }) =>
      scope === $.props.scope ? $.evolve({ open: true }) : $.model,
    ModifierHeldChanged: ($, { held }) => $.evolve({ modifierHeld: held }),
  },
  subscriptions: () => [
    appCommandShortcutSubscription("tasks", true, AppTaskCenterMsg.ToggleOpen()),
    appTaskCenterOpenSubscription("app-task-center-open-request", (scope) =>
      AppTaskCenterMsg.OpenScopeChanged({ scope }),
    ),
    commandModifierHeldSubscription("app-task-center-cmd", (held) =>
      AppTaskCenterMsg.ModifierHeldChanged({ held }),
    ),
  ],
  view: (h, model) => {
    const copy = appTaskCenterCopy(h.props.scope);
    const shortcutHintText = model.modifierHeld
      ? appCommandShortcutHint("tasks", appPageShortcutPlatform()).label
      : undefined;

    return TaskCenter(h, {
      key: `task-center-${h.props.scope}`,
      appearance: "status-link",
      description: copy.description,
      emptyMessage: copy.emptyMessage,
      emptyTitle: copy.emptyTitle,
      label: copy.label,
      open: model.open,
      shortcutHintText,
      shortcutKeys: commandShortcutKeys("tasks"),
      title: copy.title,
      onOpenChange: (open) => AppTaskCenterMsg.SetOpen({ open }),
    });
  },
});

const CropTaskCenterComponent = AppTaskCenterBase.pipe(
  Component.provide(scopedTaskCenterLayer("crop")),
);

const AnalysisTaskCenterComponent = AppTaskCenterBase.pipe(
  Component.provide(scopedTaskCenterLayer("analysis")),
);

export type AppTaskCenterOptions = {
  readonly key?: string | undefined;
  readonly scope: AppTaskScope;
};

export function AppTaskCenter<M>(h: Html.H<M>, options: AppTaskCenterOptions) {
  const target = options.scope === "crop" ? CropTaskCenterComponent : AnalysisTaskCenterComponent;
  return target(h, {
    key: options.key ?? `app-task-center-${options.scope}`,
    props: { scope: options.scope },
  });
}

const AppPageTaskCenterComponent = Html.component({
  name: "AppPageTaskCenter",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: Schema.Never,
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) => {
    const scope = appTaskScopeForPath(h.reads.nav.pathname);
    if (!scope) return View.text("");
    return AppTaskCenter(h, { key: `app-page-task-center-${scope}`, scope });
  },
});

export function AppPageTaskCenter<M>(
  h: Html.H<M>,
  options?: { readonly key?: string | undefined },
) {
  return AppPageTaskCenterComponent(h, {
    ...(options?.key !== undefined ? { key: options.key } : {}),
    props: {},
  });
}

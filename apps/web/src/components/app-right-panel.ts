import { UiSchema, type View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { RailSidebar } from "@lisca/ui/patterns";
import { Schema } from "effect";

import { appExpertModeAtom } from "../atoms/app-expert-atoms";
import { appAtomsSubscription, appRegistry } from "../state/app-registry";

const ExpertPanelMsg = UiSchema.TaggedEnum({
  Sync: {},
});

const AppExpertModeScope = Html.component({
  name: "AppRightPanelExpertScope",
  props: Schema.Struct({}),
  model: Schema.Struct({
    expertMode: Schema.Boolean,
  }),
  message: ExpertPanelMsg,
}).make({
  init: () => ({ expertMode: appRegistry.get(appExpertModeAtom) }),
  update: {
    Sync: ($) => $.evolve({ expertMode: appRegistry.get(appExpertModeAtom) }),
  },
  subscriptions: () => [
    appAtomsSubscription("app-right-panel-expert", [appExpertModeAtom], ExpertPanelMsg.Sync()),
  ],
  parts: (_p, model) => ({
    expertMode: model.expertMode,
  }),
});

export type AppRightPanelOptions<M, R = never> = {
  readonly key?: string | undefined;
  readonly children?: View.Input<M, R> | undefined;
  readonly expert?: View.Input<M, R> | undefined;
  readonly expertMode?: boolean | undefined;
};

export function AppRightPanel<M, R = never>(h: Html.H<M>, options: AppRightPanelOptions<M, R>) {
  if (options.expert === undefined) {
    return RailSidebar(h, {
      ...(options.key !== undefined ? { key: options.key } : {}),
      children: options.children,
    });
  }

  if (options.expertMode !== undefined) {
    return RailSidebar(h, {
      ...(options.key !== undefined ? { key: options.key } : {}),
      children: options.expertMode ? options.expert : options.children,
    });
  }

  return AppExpertModeScope(h, {
    ...(options.key !== undefined ? { key: `${options.key}-expert-scope` } : {}),
    props: {},
    view: ({ expertMode }) =>
      RailSidebar(h, {
        ...(options.key !== undefined ? { key: options.key } : {}),
        children: expertMode ? options.expert : options.children,
      }),
  });
}

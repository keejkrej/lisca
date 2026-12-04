import { UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { AlignStateToggleIndicator } from "@lisca/instrument";
import { Toggle } from "@lisca/ui/primitives";
import { Schema } from "effect";

import { setAppExpertMode, appExpertModeAtom } from "../atoms/app-expert-atoms";
import { CommandShortcutHint, commandShortcutKeys } from "../navigation/use-app-command-shortcut";
import { setAppAtom, appAtomsSubscription, appRegistry } from "../state/app-registry";

const ExpertToggleMsg = UiSchema.TaggedEnum({
  Toggled: { pressed: Schema.Boolean },
  Synced: {},
});

const AppExpertToggleComponent = Html.component({
  name: "AppExpertToggle",
  props: Schema.Struct({}),
  model: Schema.Struct({
    expertMode: Schema.Boolean,
  }),
  message: ExpertToggleMsg,
}).make({
  init: () => ({ expertMode: appRegistry.get(appExpertModeAtom) }),
  update: {
    Toggled: ($, { pressed }) => {
      setAppAtom(appExpertModeAtom, pressed);
      setAppExpertMode(pressed);
      return $.evolve({ expertMode: pressed });
    },
    Synced: ($) => $.evolve({ expertMode: appRegistry.get(appExpertModeAtom) }),
  },
  subscriptions: () => [
    appAtomsSubscription("app-expert-toggle-atom", [appExpertModeAtom], ExpertToggleMsg.Synced()),
  ],
  view: (h, model) =>
    Toggle(h, {
      ariaLabel: "Expert mode",
      class: "h-7 gap-2 px-2.5 text-xs",
      pressed: model.expertMode,
      size: "sm",
      variant: "outline",
      onToggle: ({ pressed }) => ExpertToggleMsg.Toggled({ pressed }),
    })
      .attr("aria-keyshortcuts", commandShortcutKeys("expert"))
      .attr("data-instrument-state-toggle", "")
      .children(
        AlignStateToggleIndicator(h, { pressed: model.expertMode }),
        h.span.children("Expert"),
        CommandShortcutHint(h, { key: "expert-hint", command: "expert", placement: "inline" }),
      ),
});

export function AppExpertToggle<M>(h: Html.H<M>, options?: { readonly key?: string | undefined }) {
  return AppExpertToggleComponent(h, {
    ...(options?.key !== undefined ? { key: options.key } : {}),
    props: {},
  });
}

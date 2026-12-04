import { UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  ConnectionStatus,
  ShellHelpDialog,
  ShellServerProvider,
  ShellThemeToggle,
  ShellWorkspaceControlSessionSchema,
  type QuickGuideTopicId,
} from "@lisca/ui/shell";
import { Schema } from "effect";

import { setAppExpertMode, appExpertModeAtom } from "../atoms/app-expert-atoms";
import { AppNavigationProvider } from "../navigation/app-router";
import { appCommandShortcutSubscription } from "../navigation/use-app-command-shortcut";
import { setAppAtom, appRegistry } from "../state/app-registry";
import { AgentActivity } from "./agent-activity";
import { AppAgentNavigation } from "./app-agent-navigation";
import { AppExpertToggle } from "./app-expert-toggle";
import { AppSettings } from "./app-settings";
import { AppPageTaskCenter } from "./app-task-center";

function appGuideTopicForPath(pathname: string): QuickGuideTopicId {
  if (pathname.startsWith("/metadata")) return "metadata";
  if (pathname.startsWith("/align")) return "align";
  if (pathname.startsWith("/annotate")) return "annotate";
  if (pathname.startsWith("/analysis")) return "analysis";
  return "assay";
}

const AppTopBarMsg = UiSchema.TaggedEnum({
  ToggleExpert: {},
  SessionsChanged: { sessions: Schema.Array(ShellWorkspaceControlSessionSchema) },
});

const AppTopBarComponent = Html.component({
  name: "AppTopBar",
  props: Schema.Struct({
    showExpert: Schema.Boolean,
  }),
  model: Schema.Struct({
    agentSessions: Schema.Array(ShellWorkspaceControlSessionSchema),
  }),
  message: AppTopBarMsg,
  reads: {
    server: ShellServerProvider,
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({ agentSessions: [] }),
  update: {
    ToggleExpert: ($) => {
      const next = !appRegistry.get(appExpertModeAtom);
      setAppAtom(appExpertModeAtom, next);
      setAppExpertMode(next);
      return $.model;
    },
    SessionsChanged: ($, { sessions }) => $.evolve({ agentSessions: sessions }),
  },
  subscriptions: () => [
    appCommandShortcutSubscription("expert", true, AppTopBarMsg.ToggleExpert()),
  ],
  view: (h, model) => {
    const agentActive = model.agentSessions.length > 0;
    const pathname = h.reads.nav.pathname;

    return h.div
      .attr("aria-label", "LiSCA status bar")
      .attr("role", "region")
      .class("grid h-full w-full grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-3")
      .children(
        h.h1.class("sr-only").children("LiSCA"),
        !agentActive
          ? [
              h.div
                .key("left")
                .class("flex min-w-0 items-center gap-2")
                .children(
                  AppPageTaskCenter(h, { key: "task-center" }),
                  h.props.showExpert ? AppExpertToggle(h, { key: "expert-toggle" }) : undefined,
                ),
              h.span
                .key("brand")
                .attr("aria-hidden", "true")
                .class("pointer-events-none text-xs font-semibold tracking-[0.2em] text-foreground")
                .children("LiSCA"),
              h.div
                .key("right")
                .class("flex items-center justify-end gap-2")
                .children(
                  ConnectionStatus(h, {
                    key: "connection-status",
                    props: { state: h.reads.server.state },
                  }),
                  ShellHelpDialog(h, {
                    key: "help-dialog",
                    props: { topic: appGuideTopicForPath(pathname) },
                  }),
                  AppSettings(h, { key: "settings" }),
                  ShellThemeToggle(h, { key: "theme-toggle", props: { class: "size-7" } }),
                ),
            ]
          : undefined,
        AgentActivity(h, {
          key: "agent-activity",
          onSessionsChange: (sessions) => AppTopBarMsg.SessionsChanged({ sessions }),
        }),
        AppAgentNavigation(h, {
          key: "agent-navigation",
          sessions: model.agentSessions,
        }),
      );
  },
});

export type AppTopBarOptions = {
  readonly key?: string | undefined;
  readonly showExpert?: boolean | undefined;
};

export function AppTopBar<M>(h: Html.H<M>, options?: AppTopBarOptions) {
  return AppTopBarComponent(h, {
    ...(options?.key !== undefined ? { key: options.key } : {}),
    props: { showExpert: options?.showExpert ?? false },
  });
}

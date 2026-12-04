import { Command, Component, Subscription, UiSchema, View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  ShellWorkspaceControlSessionSchema,
  type ShellWorkspaceControlSession,
} from "@lisca/ui/shell";
import { Effect, Schema, Stream } from "effect";

import {
  AppNavigationMessage,
  AppNavigationProvider,
  type AppRouteTo,
} from "../navigation/app-router";
import { refreshAppRoi } from "../state/app-crop-watch";
import { getActiveAppSession } from "../state/app-session-context";

const openedWorkspaces = new Set<string>();
const workspaceRoutes = new Map<string, AppRouteTo>();
const workspaceRevisions = new Map<string, number>();
let lastOperationKey: string | null = null;

function operationRoute(session: ShellWorkspaceControlSession): AppRouteTo {
  switch (session.operation?.kind) {
    case "crop":
      return "/annotate";
    case "analysis":
      return "/analysis";
    default: {
      const label = session.operation?.label.toLowerCase() ?? "";
      if (label.includes("align")) return "/align";
      return "/metadata";
    }
  }
}

const AgentNavMsg = UiSchema.TaggedEnum({
  SyncSession: {},
  NavigateTo: { to: Schema.String },
});

const FollowAgentCommand = Command.make(
  "AppFollowAgentWorkspace",
  { args: { session: ShellWorkspaceControlSessionSchema } },
  ({ session }) =>
    Effect.gen(function* () {
      let appSession: ReturnType<typeof getActiveAppSession>;
      try {
        appSession = getActiveAppSession();
      } catch {
        return Component.noop;
      }

      const prevRevision = workspaceRevisions.get(session.workspacePath);
      if (prevRevision !== session.revision) {
        workspaceRevisions.set(session.workspacePath, session.revision);
        if (openedWorkspaces.has(session.workspacePath)) {
          refreshAppRoi(session.workspacePath);
        }
      }
      if (session.mode !== "agent-running") return Component.noop;
      const operation = session.operation;
      if (!operation && openedWorkspaces.has(session.workspacePath)) return Component.noop;
      const operationKey = `${session.workspacePath}:${operation?.requestId ?? "session"}`;
      if (operationKey === lastOperationKey) return Component.noop;

      const route = yield* Effect.tryPromise({
        try: async () => {
          if (!openedWorkspaces.has(session.workspacePath)) {
            await appSession.openAssay(`${session.workspacePath}/assay.json`);
            openedWorkspaces.add(session.workspacePath);
          }
          return operationRoute(session);
        },
        catch: (cause) => cause,
      }).pipe(
        Effect.catch((cause) =>
          Effect.sync(() => {
            console.error("Could not follow the agent workspace", cause);
            return null;
          }),
        ),
      );

      if (!route) {
        return Component.noop;
      }
      lastOperationKey = operationKey;
      if (workspaceRoutes.get(session.workspacePath) === route) {
        return Component.noop;
      }
      workspaceRoutes.set(session.workspacePath, route);
      return AgentNavMsg.NavigateTo({ to: route });
    }),
);

function sessionFingerprint(session: ShellWorkspaceControlSession | undefined): string {
  if (!session) return "";
  return [
    session.workspacePath,
    session.revision,
    session.mode,
    session.operation?.requestId ?? "",
    session.operation?.kind ?? "",
    session.operation?.label ?? "",
  ].join("\0");
}

const AppAgentNavigationComponent = Html.component({
  name: "AppAgentNavigation",
  props: Schema.Struct({
    sessions: Schema.Array(ShellWorkspaceControlSessionSchema),
  }),
  model: Schema.Struct({}),
  message: AgentNavMsg,
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({}),
  update: {
    SyncSession: ($) => {
      const current = $.props.sessions[0];
      if (!current) return $.model;
      return $.run(FollowAgentCommand.make({ session: current }));
    },
    NavigateTo: ($, { to }) => $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to })),
  },
  subscriptions: ({ props }) => {
    const fingerprint = sessionFingerprint(props.sessions[0]);
    return [
      fingerprint.length > 0 &&
        Subscription.make("app-agent-nav-sync", fingerprint, () =>
          Stream.make(AgentNavMsg.SyncSession()),
        ),
    ];
  },
  view: () => View.text(""),
});

export type AppAgentNavigationOptions = {
  readonly key?: string | undefined;
  readonly sessions: readonly ShellWorkspaceControlSession[];
};

/**
 * Follow backend agent work in the visible app session. Opening and route
 * changes are keyed by workspace and operation id, so progress polling does not
 * repeatedly reset the page.
 */
export function AppAgentNavigation<M>(h: Html.H<M>, options: AppAgentNavigationOptions) {
  return AppAgentNavigationComponent(h, {
    ...(options.key !== undefined ? { key: options.key } : {}),
    props: { sessions: options.sessions },
  });
}

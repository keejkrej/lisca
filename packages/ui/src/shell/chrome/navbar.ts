import { UiSchema, type View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Schema } from "effect";

import { Icon } from "../../icons";
import { cn } from "../../lib/utils";
import { PathButton } from "../../patterns/chrome/path-button";
import { ShellServerProvider } from "../server/shell-server";
import { ShellThemeToggle } from "../theme/shell-theme";
import { ShellWorkspaceProvider, ShellWorkspaceReceives } from "../workspace/workspace";
import {
  ShellAgentActivity,
  ShellWorkspaceControlSessionSchema,
  type ShellWorkspaceControlSession,
} from "./agent-activity";
import { ConnectionStatus } from "./connection-status";
import { ShellHelpDialog, type QuickGuideTopicId } from "./help-dialog";
import { ShellSettingsDialog } from "./settings-dialog";

const NavbarAppearanceSchema = Schema.Literals(["default", "stage"]);
const QuickGuideTopicSchema = Schema.Literals([
  "align",
  "annotate",
  "metadata",
  "analysis",
  "aligner",
  "annotator",
  "assay",
]);

const NavbarStateMessage = UiSchema.TaggedEnum({
  AgentSessionsChanged: { sessions: Schema.Array(ShellWorkspaceControlSessionSchema) },
  RequestedPickWorkspace: {},
  RequestedPickSource: {},
});

const NavbarStateEvents = UiSchema.TaggedEnum({
  AgentSessionsChanged: { sessions: Schema.Array(ShellWorkspaceControlSessionSchema) },
  PickWorkspace: {},
  PickSource: {},
});

const ShellNavbarComponent = Html.component({
  name: "LiscaShellNavbar",
  props: Schema.Struct({
    title: Schema.optional(Schema.String),
    label: Schema.optional(Schema.String),
    appearance: NavbarAppearanceSchema,
    showSourceButton: Schema.Boolean,
    showToolsMenu: Schema.Boolean,
    hasPickWorkspaceOverride: Schema.Boolean,
    hasPickSourceOverride: Schema.Boolean,
    hasInferenceSlot: Schema.Boolean,
    helpTopic: Schema.optional(QuickGuideTopicSchema),
    agentActiveOverride: Schema.optional(Schema.Boolean),
  }),
  slots: ["workspaceTrailing", "endLeading", "inference"],
  model: Schema.Struct({
    agentActive: Schema.Boolean,
  }),
  message: NavbarStateMessage,
  events: NavbarStateEvents,
  reads: {
    server: ShellServerProvider,
    workspace: ShellWorkspaceProvider,
  },
}).make({
  init: () => ({ agentActive: false }),
  update: {
    AgentSessionsChanged: ($, { sessions }) =>
      $.evolve({ agentActive: sessions.length > 0 }).emit(
        NavbarStateEvents.AgentSessionsChanged({ sessions }),
      ),
    RequestedPickWorkspace: ($) =>
      $.props.hasPickWorkspaceOverride
        ? $.emit(NavbarStateEvents.PickWorkspace())
        : $.send(ShellWorkspaceProvider, ShellWorkspaceReceives.PickWorkspace()),
    RequestedPickSource: ($) =>
      $.props.hasPickSourceOverride
        ? $.emit(NavbarStateEvents.PickSource())
        : $.send(ShellWorkspaceProvider, ShellWorkspaceReceives.PickSource()),
  },
  view: (h, model) => {
    const label = h.props.label ?? h.props.title;
    const agentActive = h.props.agentActiveOverride ?? model.agentActive;
    const workspacePath = h.reads.workspace.workspacePath;
    const sourcePath = h.reads.workspace.sourcePath;
    const serverState = h.reads.server.state;
    const isStage = h.props.appearance === "stage";

    return h.header.class(cn("relative h-full", !isStage && "px-6")).children(
      h.props.title ? h.h1.class("sr-only").children(h.props.title) : undefined,
      !agentActive
        ? [
            h.div
              .class(
                cn(
                  "h-full items-center gap-4",
                  isStage ? "flex justify-between" : "grid grid-cols-[1fr_auto_1fr]",
                ),
              )
              .children(
                h.div
                  .class("flex min-w-0 max-w-[56rem] flex-wrap items-center justify-start gap-3")
                  .children(
                    PathButton(h, {
                      key: "workspace-path",
                      appearance: h.props.appearance,
                      label: "Workspace",
                      value: workspacePath,
                      icon: Icon(h, "folder", { class: "size-4 shrink-0 opacity-80" }),
                      onPress: NavbarStateMessage.RequestedPickWorkspace(),
                    }),
                    h.slots.workspaceTrailing,
                    h.props.showSourceButton
                      ? PathButton(h, {
                          key: "source-path",
                          appearance: h.props.appearance,
                          label: "Source",
                          value: sourcePath,
                          icon: Icon(h, "hard-drive", { class: "size-4 shrink-0 opacity-80" }),
                          preserveExtension: isStage,
                          disabled: !workspacePath,
                          onPress: workspacePath
                            ? NavbarStateMessage.RequestedPickSource()
                            : undefined,
                        })
                      : undefined,
                  ),
                !isStage ? h.div : undefined,
                h.div
                  .class("flex min-w-0 items-center justify-end justify-self-end gap-1 sm:gap-2")
                  .children(
                    ConnectionStatus(h, {
                      key: "connection-status",
                      props: { state: serverState },
                    }),
                    h.props.showToolsMenu ? h.slots.endLeading : undefined,
                    h.props.helpTopic
                      ? ShellHelpDialog(h, {
                          key: "help-dialog",
                          props: { topic: h.props.helpTopic },
                        })
                      : undefined,
                    ShellSettingsDialog(h, {
                      key: "settings-dialog",
                      inferenceSlot: h.props.hasInferenceSlot ? h.slots.inference : undefined,
                      productName: h.props.title,
                    }),
                    ShellThemeToggle(h, { key: "theme-toggle", props: {} }),
                  ),
              ),
            label
              ? h.span
                  .attr("aria-hidden", "true")
                  .class(
                    "pointer-events-none absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 text-xs font-semibold tracking-[0.2em] text-foreground",
                  )
                  .children(label)
              : undefined,
          ]
        : undefined,
      ShellAgentActivity(h, {
        key: "agent-activity",
        props: {},
        onEmit: {
          SessionsChanged: ({ sessions }) => NavbarStateMessage.AgentSessionsChanged({ sessions }),
        },
      }),
    );
  },
});

export type ShellNavbarOptions<M, R = never> = {
  readonly key?: string | undefined;
  /** Screen-reader application title rendered as the page's primary heading. */
  readonly title?: string | undefined;
  /** Visible label centered in the bar; falls back to `title`. */
  readonly label?: string | undefined;
  readonly appearance?: "default" | "stage" | undefined;
  /** Show the source path/action button (default: true). */
  readonly showSourceButton?: boolean | undefined;
  /** Show the `endLeading` action slot (default: true). */
  readonly showToolsMenu?: boolean | undefined;
  /** Insert next to the workspace action in the left path group. */
  readonly workspaceTrailing?: View.Input<M, R> | undefined;
  /** Override workspace action. */
  readonly onPickWorkspace?: M | undefined;
  /** Override source action. */
  readonly onPickSource?: M | undefined;
  /** Insert before the theme toggle (e.g. aligner Tools menu). */
  readonly endLeading?: View.Input<M, R> | undefined;
  /** Optional quick-guide topic shown via an info button in the header. */
  readonly helpTopic?: QuickGuideTopicId | undefined;
  /** Optional Inference tab content in Settings (for Studio and Annotator). */
  readonly inferenceSlot?: View.Input<M, R> | undefined;
  /** Called whenever active MCP workspace control sessions change. */
  readonly onAgentSessionsChange?:
    | ((sessions: readonly ShellWorkspaceControlSession[]) => M | undefined)
    | undefined;
  /** Whether an agent session is currently active (optional external override). */
  readonly agentActive?: boolean | undefined;
};

export type ShellNavbarProps<M = never, R = never> = ShellNavbarOptions<M, R>;

/**
 * Shared shell chrome: workspace/source paths, server status, theme.
 * Requires `ShellServerProvider` and `ShellWorkspaceProvider` above in the tree.
 */
function ShellNavbarRoot<M, R = never>(h: Html.H<M>, options: ShellNavbarOptions<M, R> = {}) {
  const slots: {
    workspaceTrailing?: View.Input<M, R>;
    endLeading?: View.Input<M, R>;
    inference?: View.Input<M, R>;
  } = {};
  if (options.workspaceTrailing !== undefined) slots.workspaceTrailing = options.workspaceTrailing;
  if (options.endLeading !== undefined) slots.endLeading = options.endLeading;
  if (options.inferenceSlot !== undefined) slots.inference = options.inferenceSlot;

  return ShellNavbarComponent(h, {
    ...(options.key !== undefined ? { key: options.key } : {}),
    props: {
      ...(options.title !== undefined ? { title: options.title } : {}),
      ...(options.label !== undefined ? { label: options.label } : {}),
      appearance: options.appearance ?? "default",
      showSourceButton: options.showSourceButton !== false,
      showToolsMenu: options.showToolsMenu !== false,
      hasPickWorkspaceOverride: options.onPickWorkspace !== undefined,
      hasPickSourceOverride: options.onPickSource !== undefined,
      hasInferenceSlot: options.inferenceSlot !== undefined,
      ...(options.helpTopic !== undefined ? { helpTopic: options.helpTopic } : {}),
      ...(options.agentActive !== undefined ? { agentActiveOverride: options.agentActive } : {}),
    },
    slots,
    onEmit: {
      AgentSessionsChanged: ({ sessions }) => options.onAgentSessionsChange?.(sessions),
      PickWorkspace: () => options.onPickWorkspace,
      PickSource: () => options.onPickSource,
    },
  });
}

export type ShellNavbarAnnotatorOptions<M, R = never> = {
  readonly key?: string | undefined;
  readonly appearance?: "default" | "stage" | undefined;
  readonly endLeading?: View.Input<M, R> | undefined;
  readonly inferenceSlot?: View.Input<M, R> | undefined;
  readonly onAgentSessionsChange?:
    | ((sessions: readonly ShellWorkspaceControlSession[]) => M | undefined)
    | undefined;
  readonly onPickWorkspace?: M | undefined;
  readonly agentActive?: boolean | undefined;
};

export type ShellNavbarAnnotatorProps<M = never, R = never> = ShellNavbarAnnotatorOptions<M, R>;

function ShellNavbarAnnotator<M, R = never>(
  h: Html.H<M>,
  options: ShellNavbarAnnotatorOptions<M, R> = {},
) {
  return ShellNavbarRoot(h, {
    ...options,
    helpTopic: "annotator",
    showSourceButton: false,
    title: "LiSCA",
  });
}

export type ShellNavbarAlignerOptions<M, R = never> = {
  readonly key?: string | undefined;
  readonly appearance?: "default" | "stage" | undefined;
  readonly endLeading?: View.Input<M, R> | undefined;
  readonly onAgentSessionsChange?:
    | ((sessions: readonly ShellWorkspaceControlSession[]) => M | undefined)
    | undefined;
  readonly onPickSource?: M | undefined;
  readonly onPickWorkspace?: M | undefined;
  readonly agentActive?: boolean | undefined;
};

export type ShellNavbarAlignerProps<M = never, R = never> = ShellNavbarAlignerOptions<M, R>;

function ShellNavbarAligner<M, R = never>(
  h: Html.H<M>,
  options: ShellNavbarAlignerOptions<M, R> = {},
) {
  return ShellNavbarRoot(h, {
    ...options,
    helpTopic: "aligner",
    showToolsMenu: options.endLeading !== undefined,
    title: "LiSCA",
  });
}

export type ShellNavbarCompound = typeof ShellNavbarRoot & {
  readonly Annotator: typeof ShellNavbarAnnotator;
  readonly Aligner: typeof ShellNavbarAligner;
};

export const ShellNavbar: ShellNavbarCompound = Object.assign(ShellNavbarRoot, {
  Annotator: ShellNavbarAnnotator,
  Aligner: ShellNavbarAligner,
});

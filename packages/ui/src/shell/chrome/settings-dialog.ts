import { Command, Component, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Effect, Schema } from "effect";

import { Button } from "../../components/ui/button";
import {
  Sidebar,
  SidebarContent,
  SidebarGroup,
  SidebarGroupContent,
  SidebarInset,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
} from "../../components/ui/sidebar";
import { Icon } from "../../icons";
import { ModalScrim } from "../../patterns/modal/modal-scrim";
import { StartupUpdateCheck } from "./update-settings";

const DesktopMcpStatusSchema = Schema.Struct({
  product: Schema.String,
  enabled: Schema.Boolean,
  running: Schema.Boolean,
  url: Schema.String,
  token: Schema.String,
  toolCount: Schema.Number,
  claudeCommand: Schema.String,
  error: Schema.optional(Schema.NullOr(Schema.String)),
});
type DesktopMcpStatus = typeof DesktopMcpStatusSchema.Type;

type DesktopMcpBridge = {
  readonly product?: string | undefined;
  readonly mcpStatus?: () => Promise<DesktopMcpStatus>;
  readonly mcpSetEnabled?: (enabled: boolean) => Promise<DesktopMcpStatus>;
};

const PRODUCT_LABEL: Record<string, string> = {
  lisca: "LiSCA",
};

function desktopMcpBridge(): DesktopMcpBridge | null {
  if (typeof window === "undefined") return null;
  const desktop = (window as Window & { liscaDesktop?: DesktopMcpBridge }).liscaDesktop;
  return desktop ?? null;
}

const AgentSettingsMessage = UiSchema.TaggedEnum({
  Loaded: { status: Schema.NullOr(DesktopMcpStatusSchema) },
  ToggleClicked: {},
  ToggleFinished: {
    status: Schema.NullOr(DesktopMcpStatusSchema),
    error: Schema.NullOr(Schema.String),
  },
  CopyClicked: { key: Schema.String, command: Schema.String },
  Copied: { key: Schema.String },
  ResetCopied: {},
  CopyFailed: {},
});

const LoadMcpStatusCommand = Command.make("LiscaLoadMcpStatus", { args: {} }, () =>
  Effect.gen(function* () {
    const bridge = desktopMcpBridge();
    if (!bridge?.mcpStatus) return AgentSettingsMessage.Loaded({ status: null });
    return yield* Effect.tryPromise({
      try: () => bridge.mcpStatus!(),
      catch: () => null,
    }).pipe(
      Effect.map((status) => AgentSettingsMessage.Loaded({ status })),
      Effect.catch(() => Effect.succeed(AgentSettingsMessage.Loaded({ status: null }))),
    );
  }),
);

const SetMcpEnabledCommand = Command.make(
  "LiscaSetMcpEnabled",
  { args: { enabled: Schema.Boolean } },
  ({ enabled }) =>
    Effect.gen(function* () {
      const bridge = desktopMcpBridge();
      if (!bridge?.mcpSetEnabled) {
        return AgentSettingsMessage.ToggleFinished({ status: null, error: null });
      }
      return yield* Effect.tryPromise({
        try: () => bridge.mcpSetEnabled!(enabled),
        catch: (error) =>
          error instanceof Error ? error.message : "Could not change the MCP server.",
      }).pipe(
        Effect.map((status) => AgentSettingsMessage.ToggleFinished({ status, error: null })),
        Effect.catch((error) =>
          Effect.succeed(AgentSettingsMessage.ToggleFinished({ status: null, error })),
        ),
      );
    }),
);

const CopyMcpCommand = Command.make(
  "LiscaCopyMcpCommand",
  { args: { key: Schema.String, command: Schema.String } },
  ({ key, command }) =>
    Effect.tryPromise({
      try: () => navigator.clipboard.writeText(command),
      catch: () => undefined,
    }).pipe(
      Effect.as(AgentSettingsMessage.Copied({ key })),
      Effect.catch(() => Effect.succeed(AgentSettingsMessage.CopyFailed())),
    ),
);

const ResetMcpCopiedCommand = Command.make("LiscaResetMcpCopied", { args: {} }, () =>
  Effect.sleep("1500 millis").pipe(Effect.as(AgentSettingsMessage.ResetCopied())),
);

const AgentSettingsPanel = Html.component({
  name: "LiscaAgentSettingsPanel",
  props: Schema.Struct({
    productName: Schema.String,
  }),
  model: Schema.Struct({
    status: Schema.NullOr(DesktopMcpStatusSchema),
    busy: Schema.Boolean,
    copiedKey: Schema.NullOr(Schema.String),
    message: Schema.NullOr(Schema.String),
  }),
  message: AgentSettingsMessage,
}).make({
  init: ($) =>
    $.set({ status: null, busy: false, copiedKey: null, message: null }).run(
      LoadMcpStatusCommand.make(),
    ),
  update: {
    Loaded: ($, { status }) => $.evolve({ status }),
    ToggleClicked: ($) => {
      const current = $.model.status;
      if (!current) return $.model;
      return $.evolve({ busy: true, message: null }).run(
        SetMcpEnabledCommand.make({ enabled: !current.enabled }),
      );
    },
    ToggleFinished: ($, { status, error }) =>
      $.evolve({
        busy: false,
        status: status ?? $.model.status,
        message: error,
      }),
    CopyClicked: ($, { key, command }) => $.run(CopyMcpCommand.make({ key, command })),
    Copied: ($, { key }) => $.evolve({ copiedKey: key }).run(ResetMcpCopiedCommand.make()),
    ResetCopied: ($) => $.evolve({ copiedKey: null }),
    CopyFailed: ($) => $.evolve({ message: "Could not copy prompt to clipboard." }),
  },
  view: (h, model) => {
    const promptBox = (key: string, text: string, ariaLabel: string) => {
      const isCopied = model.copiedKey === key;
      return h.div
        .class(
          "flex items-start justify-between gap-2 rounded-md border border-border bg-muted/60 px-3 py-2.5",
        )
        .children(
          h.code
            .class(
              "min-w-0 flex-1 whitespace-pre-wrap break-words font-mono text-xs leading-5 text-foreground",
            )
            .children(text),
          Button(h, {
            ariaLabel: isCopied ? "Copied" : ariaLabel,
            class: "size-6 shrink-0 text-muted-foreground hover:text-foreground",
            size: "icon-sm",
            type: "button",
            variant: "ghost",
            onPress: AgentSettingsMessage.CopyClicked({ key, command: text }),
          }).children(Icon(h, isCopied ? "check" : "copy", { class: "size-3.5" })),
        );
    };

    const bridge = desktopMcpBridge();
    if (!bridge?.mcpStatus) {
      const connectPrompt = `Connect to ${h.props.productName} in this browser tab using WebMCP and inspect the open workspace.`;
      const tryPrompt = `Check which positions are aligned in this workspace, crop any remaining positions, and summarize the analysis results.`;
      return h.div
        .class("flex flex-col gap-5")
        .children(
          h.div
            .class("space-y-1")
            .children(
              h.h3.class("text-sm font-semibold text-foreground").children("Connect your agent"),
              h.p
                .class("text-xs text-muted-foreground")
                .children(
                  `Use WebMCP in Chromium-based browsers so your agent can drive this ${h.props.productName} session directly.`,
                ),
            ),
          h.ol
            .class("relative flex flex-col gap-5")
            .children(
              h.li
                .class("grid grid-cols-[1.5rem_minmax(0,1fr)] items-start gap-3")
                .children(
                  h.span
                    .class(
                      "flex size-6 items-center justify-center rounded-full border border-border bg-muted/50 font-mono text-[11px] font-medium text-muted-foreground",
                    )
                    .children("1"),
                  h.div
                    .class("flex min-w-0 flex-col gap-2")
                    .children(
                      h.p
                        .class("text-sm font-medium leading-6 text-foreground")
                        .children("Paste this into your agent"),
                      h.p
                        .class("text-xs leading-relaxed text-muted-foreground")
                        .children(
                          "OpenCode, Claude Code, Codex, Cursor, or any agent with browser WebMCP access.",
                        ),
                      promptBox("webmcp-connect", connectPrompt, "Copy connect prompt"),
                    ),
                ),
              h.li
                .class("grid grid-cols-[1.5rem_minmax(0,1fr)] items-start gap-3")
                .children(
                  h.span
                    .class(
                      "flex size-6 items-center justify-center rounded-full border border-border bg-muted/50 font-mono text-[11px] font-medium text-muted-foreground",
                    )
                    .children("2"),
                  h.div
                    .class("flex min-w-0 flex-col gap-2")
                    .children(
                      h.p.class("text-sm font-medium leading-6 text-foreground").children("Try it"),
                      h.p
                        .class("text-xs leading-relaxed text-muted-foreground")
                        .children("Ask your agent something like:"),
                      promptBox("webmcp-try", tryPrompt, "Copy example prompt"),
                    ),
                ),
            ),
          model.message
            ? h.p.attr("role", "alert").class("text-xs text-destructive").children(model.message)
            : undefined,
          h.p
            .class("border-t border-border pt-3 text-xs text-muted-foreground")
            .children(
              `Using the desktop app? Open desktop Settings → Agents to enable the local MCP server.`,
            ),
        );
    }

    const current = model.status;
    return h.div.class("flex flex-col gap-4").children(
      h.p
        .class("text-sm text-muted-foreground")
        .children(
          `Let Claude Code and other MCP clients drive this running ${h.props.productName} app. The server listens on loopback only, uses the same live backend as the UI, and requires the bearer token below. No Node.js or source checkout is needed.`,
        ),
      current
        ? [
            h.p
              .class("text-sm text-muted-foreground")
              .children(
                current.running
                  ? `MCP is running with ${current.toolCount} tools at ${current.url}`
                  : "MCP is stopped.",
              ),
            Button(h, {
              class: "self-start",
              disabled: model.busy,
              type: "button",
              variant: "outline",
              onPress: AgentSettingsMessage.ToggleClicked(),
            }).children(current.enabled ? "Disable MCP" : "Enable MCP"),
            current.enabled
              ? h.div.class("flex flex-col gap-2").children(
                  h.div.class("flex items-center justify-between gap-2").children(
                    h.p
                      .class("text-sm font-medium text-foreground")
                      .children("Connect Claude Code"),
                    Button(h, {
                      size: "sm",
                      type: "button",
                      variant: "outline",
                      onPress: AgentSettingsMessage.CopyClicked({
                        key: "desktop-mcp",
                        command: current.claudeCommand,
                      }),
                    }).children(model.copiedKey === "desktop-mcp" ? "Copied" : "Copy command"),
                  ),
                  h.p
                    .class("text-sm text-muted-foreground")
                    .children("Run this command once in a terminal, then ask Claude to use LiSCA:"),
                  promptBox("desktop-mcp", current.claudeCommand, "Copy command"),
                )
              : undefined,
            current.error
              ? h.p.attr("role", "alert").class("text-sm text-destructive").children(current.error)
              : undefined,
          ]
        : undefined,
      model.message
        ? h.p.attr("role", "alert").class("text-sm text-destructive").children(model.message)
        : undefined,
    );
  },
});

const SettingsSectionSchema = Schema.Literals(["updates", "agents"]);

const SettingsDialogMessage = UiSchema.TaggedEnum({
  Opened: {},
  Closed: {},
  SelectedSection: { section: SettingsSectionSchema },
});

const ShellSettingsDialogComponent = Html.component({
  name: "LiscaSettingsDialog",
  props: Schema.Struct({
    productName: Schema.String,
    triggerVariant: Schema.Literals(["ghost", "outline"]),
  }),
  model: Schema.Struct({
    open: Schema.Boolean,
    section: SettingsSectionSchema,
  }),
  message: SettingsDialogMessage,
  restore: false,
}).make({
  init: () => ({ open: false, section: "updates" as const }),
  update: {
    Opened: ($) => $.evolve({ open: true }),
    Closed: ($) => $.evolve({ open: false }),
    SelectedSection: ($, { section }) => $.evolve({ section }),
  },
  view: (h, model) =>
    h.span.class("inline-flex").children(
      Button(h, {
        ariaLabel: "Settings",
        class: "size-7",
        size: "icon",
        type: "button",
        variant: h.props.triggerVariant,
        onPress: SettingsDialogMessage.Opened(),
      }).children(Icon(h, "gear", { class: "size-4" })),
      model.open
        ? ModalScrim(h, {
            maxWidth: "lg",
            surfaceClass: "gap-0 overflow-hidden p-0",
            ariaLabelledby: "shell-settings-title",
            onDismiss: () => SettingsDialogMessage.Closed(),
            children: [
              h.div
                .class("flex items-start justify-between gap-4 border-b border-border px-5 py-4")
                .children(
                  h.div
                    .class("space-y-1")
                    .children(
                      h.h2
                        .attr("id", "shell-settings-title")
                        .class("font-semibold text-foreground text-lg")
                        .children("Settings"),
                      h.p
                        .class("text-muted-foreground text-sm")
                        .children("Startup updates and local agent access."),
                    ),
                  Button(h, {
                    ariaLabel: "Close Settings",
                    size: "icon-sm",
                    type: "button",
                    variant: "ghost",
                    onPress: SettingsDialogMessage.Closed(),
                  }).children(Icon(h, "x")),
                ),
              SidebarProvider(h, { class: "min-h-72" })
                .style({ "--sidebar-width": "10rem" })
                .children(
                  Sidebar(h, { class: "h-auto border-r border-sidebar-border" }).children(
                    SidebarContent(h).children(
                      SidebarGroup(h).children(
                        SidebarGroupContent(h).children(
                          SidebarMenu(h)
                            .attr("aria-label", "Settings")
                            .children(
                              SidebarMenuItem(h).children(
                                SidebarMenuButton(h, {
                                  isActive: model.section === "updates",
                                })
                                  .attr(
                                    "aria-current",
                                    model.section === "updates" ? "page" : undefined,
                                  )
                                  .on(
                                    "click",
                                    SettingsDialogMessage.SelectedSection({ section: "updates" }),
                                  )
                                  .children("Updates"),
                              ),
                              SidebarMenuItem(h).children(
                                SidebarMenuButton(h, {
                                  isActive: model.section === "agents",
                                })
                                  .attr(
                                    "aria-current",
                                    model.section === "agents" ? "page" : undefined,
                                  )
                                  .on(
                                    "click",
                                    SettingsDialogMessage.SelectedSection({ section: "agents" }),
                                  )
                                  .children("Agents"),
                              ),
                            ),
                        ),
                      ),
                    ),
                  ),
                  SidebarInset(h, { class: "min-w-0 p-5" }).children(
                    model.section === "updates"
                      ? StartupUpdateCheck(h, { key: "updates", props: {} })
                      : AgentSettingsPanel(h, {
                          key: "agents",
                          props: { productName: h.props.productName },
                        }),
                  ),
                ),
            ],
          })
        : undefined,
    ),
});

export type ShellSettingsDialogOptions<M> = {
  readonly key?: string | undefined;
  readonly productName?: string | undefined;
  readonly triggerVariant?: "ghost" | "outline" | undefined;
};

export type ShellSettingsDialogProps<M = never> = ShellSettingsDialogOptions<M>;

/**
 * Shared Settings modal for LiSCA: startup update check and local MCP agent access.
 */
export function ShellSettingsDialog<M>(h: Html.H<M>, options: ShellSettingsDialogOptions<M> = {}) {
  const bridge = desktopMcpBridge();
  const resolvedProduct = options.productName ?? PRODUCT_LABEL[bridge?.product ?? ""] ?? "LiSCA";

  return ShellSettingsDialogComponent(h, {
    ...(options.key !== undefined ? { key: options.key } : {}),
    props: {
      productName: resolvedProduct,
      triggerVariant: options.triggerVariant ?? "ghost",
    },
  });
}

void Component;

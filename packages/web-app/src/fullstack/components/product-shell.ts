import { Command, Router, Subscription, UiSchema, type Component, type View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { AlignStateToggleIndicator, TaskCenter } from "@lisca/instrument";
import { RailSidebar } from "@lisca/ui/patterns";
import { Toggle } from "@lisca/ui/primitives";
import {
  AppShell,
  ConnectionStatus,
  ShellHelpDialog,
  ShellSettingsDialog,
  ShellThemeToggle,
} from "@lisca/ui/shell";
import { Effect, Queue, Schema, Stream } from "effect";

import type { FullstackApi } from "../api";
import { FullstackRoute } from "../routes";
import { HostedInferenceStatus } from "./inference-status";

const SectionSchema = Schema.Literals(["workspace", "metadata", "align", "annotate", "analysis"]);
export type ProductSection = typeof SectionSchema.Type;

const stages = [
  { section: "workspace", label: "Assay", number: "I", route: FullstackRoute.Workspace },
  { section: "metadata", label: "Metadata", number: "II", route: FullstackRoute.Metadata },
  { section: "align", label: "Align", number: "III", route: FullstackRoute.Align },
  { section: "annotate", label: "Annotate", number: "IV", route: FullstackRoute.Annotate },
  { section: "analysis", label: "Analysis", number: "V", route: FullstackRoute.Analysis },
] as const;

const NavigationMessage = UiSchema.TaggedEnum({
  ModifierChanged: { held: Schema.Boolean },
  StageRequested: { index: Schema.Number },
});
const NavigationEvents = UiSchema.TaggedEnum({
  Requested: { route: FullstackRoute },
});

const ProductNavigation = Html.component({
  name: "ProductNavigation",
  props: Schema.Struct({
    active: SectionSchema,
    workspacePath: Schema.optional(Schema.String),
    controlled: Schema.Boolean,
  }),
  model: Schema.Struct({ modifierHeld: Schema.Boolean }),
  message: NavigationMessage,
  events: NavigationEvents,
}).make({
  init: () => ({ modifierHeld: false }),
  update: {
    ModifierChanged: ($, { held }) => $.evolve({ modifierHeld: held }),
    StageRequested: ($, { index }) => {
      const step = stages[index];
      if (step === undefined || step.section === $.props.active) return $.model;
      const search =
        $.props.workspacePath === undefined ? {} : { workspace: $.props.workspacePath };
      const route = step.route({ search });
      return $.props.controlled
        ? $.emit(NavigationEvents.Requested({ route }))
        : $.run(Router.push(FullstackRoute, route).pipe(Command.asNoop));
    },
  },
  subscriptions: ({ props }) => [
    Subscription.make("product-stage-shortcuts", props.active, (active) =>
      Stream.callback<typeof NavigationMessage.Type>((queue) => {
        if (typeof window === "undefined") return Effect.void;
        const mac = /Mac|iPhone|iPad|iPod/i.test(navigator.platform);
        const held = (event: KeyboardEvent) => (mac ? event.metaKey : event.ctrlKey);
        const modifierChanged = (event: KeyboardEvent) =>
          Queue.offerUnsafe(queue, NavigationMessage.ModifierChanged({ held: held(event) }));
        const onKeyDown = (event: KeyboardEvent) => {
          modifierChanged(event);
          if (!held(event) || event.altKey || event.shiftKey || event.isComposing || event.repeat) {
            return;
          }
          const current = stages.findIndex((stage) => stage.section === active);
          const next =
            event.key === "ArrowUp"
              ? current - 1
              : event.key === "ArrowDown"
                ? current + 1
                : /^[1-5]$/.test(event.key)
                  ? Number(event.key) - 1
                  : -1;
          if (stages[next] === undefined) return;
          event.preventDefault();
          Queue.offerUnsafe(queue, NavigationMessage.StageRequested({ index: next }));
        };
        const onBlur = () =>
          Queue.offerUnsafe(queue, NavigationMessage.ModifierChanged({ held: false }));
        window.addEventListener("keydown", onKeyDown, true);
        window.addEventListener("keyup", modifierChanged);
        window.addEventListener("blur", onBlur);
        return Effect.addFinalizer(() =>
          Effect.sync(() => {
            window.removeEventListener("keydown", onKeyDown, true);
            window.removeEventListener("keyup", modifierChanged);
            window.removeEventListener("blur", onBlur);
          }),
        );
      }),
    ),
  ],
  view: (h, model) => {
    const activeStep = stages.findIndex((stage) => stage.section === h.props.active);
    const search = h.props.workspacePath === undefined ? {} : { workspace: h.props.workspacePath };
    const mac =
      typeof navigator !== "undefined" && /Mac|iPhone|iPad|iPod/i.test(navigator.platform);
    const hint = (key: string) =>
      model.modifierHeld
        ? h.span
            .attr("aria-hidden", "true")
            .class("ml-auto inline-flex shrink-0 items-center text-[10px] font-medium leading-none")
            .children(
              mac ? "⌘" : "Ctrl+",
              h.span.class("inline-flex w-3 justify-center").children(key),
            )
        : undefined;

    return h.nav
      .attr("aria-label", "Primary")
      .class("flex h-full min-h-0 flex-col justify-center py-2.5")
      .children(
        h.div
          .class("ml-rail-inset flex max-h-full w-rail-content min-h-0 min-w-0 flex-col gap-1")
          .children(
            h.div.class("flex h-3 shrink-0 pr-3").children(hint("↑")),
            h.div.class("relative h-[22.25rem] min-h-9 shrink overflow-hidden").children(
              h.div
                .attr("aria-hidden", "true")
                .attr("data-slot", "app-step-window")
                .class(
                  "pointer-events-none absolute inset-x-0 top-1/2 h-9 -translate-y-1/2 bg-selected",
                ),
              h.div
                .attr("data-slot", "app-step-track")
                .class(
                  "absolute inset-x-0 top-1/2 -mt-4.5 flex flex-col gap-1 transition-transform duration-300 ease-in-out motion-reduce:transition-none",
                )
                .style({ transform: `translateY(${-activeStep * 2.5}rem)` })
                .children(
                  stages.map((step, index) => {
                    const active = step.section === h.props.active;
                    const link = h.a
                      .key(step.section)
                      .attr("href", FullstackRoute.print(step.route({ search })))
                      .attr("aria-current", active ? "page" : undefined)
                      .attr("aria-keyshortcuts", `${mac ? "Meta" : "Control"}+${index + 1}`)
                      .attr("data-section", step.section)
                      .attr("data-active", active ? "true" : undefined)
                      .class(
                        `group flex h-9 w-full min-w-0 shrink-0 items-center gap-3 bg-transparent pr-3 pl-8 text-left text-foreground outline-none transition-colors focus-visible:-outline-offset-2 focus-visible:outline-2 focus-visible:outline-solid focus-visible:outline-ring ${active ? "" : "hover:bg-secondary"}`,
                      );
                    return (
                      h.props.controlled
                        ? link.on("click", NavigationMessage.StageRequested({ index }), {
                            preventDefault: true,
                          })
                        : link
                    ).children(
                      h.span
                        .attr("aria-hidden", "true")
                        .class("w-7 shrink-0 text-left text-[11px] leading-[14px] tabular-nums")
                        .children(step.number),
                      h.span
                        .class(
                          `min-w-0 truncate text-sm leading-[18px] ${active ? "font-semibold" : "font-medium"}`,
                        )
                        .children(step.label),
                      hint(String(index + 1)),
                    );
                  }),
                ),
            ),
            h.div.class("flex h-3 shrink-0 pr-3").children(hint("↓")),
          ),
      );
  },
});

const ExpertMessage = UiSchema.TaggedEnum({ Changed: { enabled: Schema.Boolean } });

export const ProductExpertMode = Html.component({
  name: "ProductExpertMode",
  props: Schema.Struct({}),
  model: Schema.Struct({ enabled: Schema.Boolean }),
  message: ExpertMessage,
  shares: {
    value: ({ model }) => model,
    schema: Schema.Struct({ enabled: Schema.Boolean }),
    receives: ["Changed"],
  },
}).make({
  init: () => ({ enabled: false }),
  update: { Changed: ($, { enabled }) => $.evolve({ enabled }) },
  parts: (_props, model) => model,
});

const ExpertToggle = Html.component({
  name: "ProductExpertToggle",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: ExpertMessage,
  reads: { mode: ProductExpertMode },
}).make({
  init: () => ({}),
  update: {
    Changed: ($, { enabled }) => $.send(ProductExpertMode, ExpertMessage.Changed({ enabled })),
  },
  view: (h) => {
    const pressed = h.reads.mode.enabled;
    return Toggle(h, {
      ariaLabel: "Expert mode",
      class: "h-7 gap-2 px-2.5 text-xs",
      pressed,
      size: "sm",
      variant: "outline",
      onToggle: ({ pressed: enabled }) => ExpertMessage.Changed({ enabled }),
    })
      .attr("data-instrument-state-toggle", "")
      .children(AlignStateToggleIndicator(h, { pressed }), h.span.children("Expert"));
  },
});

export function ProductShell<M, R = never>(
  h: Html.H<M>,
  options: {
    readonly active: ProductSection;
    readonly workspacePath: string | undefined;
    readonly right?: View.Input<M, R> | undefined;
    readonly main?: View.Input<M, R> | undefined;
    readonly children?: View.Input<M, R> | undefined;
    readonly contentClass?: string | undefined;
    readonly showExpert?: boolean | undefined;
    readonly onNavigate?: ((route: FullstackRoute) => M) | undefined;
  },
) {
  return AppShell<
    M,
    | R
    | Router.Push
    | FullstackApi
    | Component.Shared<"ShellThemeProvider">
    | Component.Shared<"ProductExpertMode">
  >(h, {
    key: "product-shell",
    left: ProductNavigation(h, {
      key: "app-nav-rail",
      props: {
        active: options.active,
        controlled: options.onNavigate !== undefined,
        ...(options.workspacePath === undefined ? {} : { workspacePath: options.workspacePath }),
      },
      onEmit: { Requested: ({ route }) => options.onNavigate?.(route) },
    }),
    topBar: h.div
      .attr("aria-label", "LiSCA status bar")
      .attr("role", "region")
      .class("grid h-full w-full grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-3")
      .children(
        h.h1.class("sr-only").children("LiSCA"),
        h.div.class("flex min-w-0 items-center gap-2").children(
          options.active === "annotate" || options.active === "analysis"
            ? TaskCenter(h, {
                key: "task-center",
                appearance: "status-link",
                title: "Tasks",
                description:
                  options.active === "annotate"
                    ? "Background crop computations"
                    : "Background analysis computations",
                emptyTitle:
                  options.active === "annotate" ? "No crop tasks yet" : "No analysis tasks yet",
              })
            : undefined,
          options.showExpert ? ExpertToggle(h, { key: "expert-toggle", props: {} }) : undefined,
        ),
        h.span
          .attr("aria-hidden", "true")
          .class("pointer-events-none text-xs font-semibold tracking-[0.2em] text-foreground")
          .children("LiSCA"),
        h.div.class("flex items-center justify-end gap-2").children(
          ConnectionStatus(h, { key: "connection-status", props: {} }),
          ShellHelpDialog(h, {
            key: "help-dialog",
            props: { topic: options.active === "workspace" ? "assay" : options.active },
          }),
          ShellSettingsDialog(h, {
            key: "settings",
            inferenceSlot: HostedInferenceStatus(h, { key: "host-inference", props: {} }),
            productName: "LiSCA",
            triggerVariant: "outline",
          }),
          ShellThemeToggle(h, { key: "theme-toggle", props: { class: "size-7" } }),
        ),
      ),
    ...(options.right === undefined ? {} : { right: RailSidebar(h, { children: options.right }) }),
    main:
      options.main ??
      AppShell.MainScroll(h, {
        key: "product-main",
        class: "min-h-0 flex-1",
        contentClass: options.contentClass ?? "items-center",
        children: options.children,
      }),
  });
}

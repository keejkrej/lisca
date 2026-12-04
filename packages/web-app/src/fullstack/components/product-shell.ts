import type { View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { AppShell } from "@lisca/ui/shell";

import { FullstackRoute } from "../routes";

export type ProductSection = "workspace" | "metadata" | "align" | "annotate" | "analysis";

const placeholderSections = ["Tasks"] as const;

/**
 * The product's instrument shell. It is the real `@lisca/ui` AppShell; the
 * link list and the pending stage labels are the fullstack product's own.
 */
export function ProductShell<M, R = never>(
  h: Html.H<M>,
  options: {
    readonly active: ProductSection;
    readonly workspacePath: string | undefined;
    readonly right?: View.Input<M, R> | undefined;
    readonly children: View.Input<M, R>;
  },
) {
  const link = (section: ProductSection, label: string, route: FullstackRoute) =>
    h.a
      .key(`nav-${section}`)
      .attr("href", FullstackRoute.print(route))
      .attr("data-section", section)
      .attr("data-active", options.active === section ? "true" : undefined)
      .class(
        options.active === section
          ? "rounded px-2 py-1 text-sm font-semibold text-foreground"
          : "rounded px-2 py-1 text-sm text-muted-foreground hover:text-foreground",
      )
      .children(label);

  const destination = (route: FullstackRoute) =>
    options.workspacePath === undefined
      ? route
      : FullstackRoute.match(route, {
          Workspace: (current) =>
            FullstackRoute.Workspace({
              search: { ...current.search, workspace: options.workspacePath },
            }),
          Metadata: (current) =>
            FullstackRoute.Metadata({
              search: { ...current.search, workspace: options.workspacePath },
            }),
          Align: (current) =>
            FullstackRoute.Align({
              search: { ...current.search, workspace: options.workspacePath },
            }),
          Annotate: (current) =>
            FullstackRoute.Annotate({
              search: { ...current.search, workspace: options.workspacePath },
            }),
          Analysis: (current) =>
            FullstackRoute.Analysis({
              search: { ...current.search, workspace: options.workspacePath },
            }),
          NotFound: () => route,
        });

  return AppShell(h, {
    key: "product-shell",
    leftWidthClass: "w-56",
    left: h.nav
      .attr("aria-label", "Assay stages")
      .class("flex h-full flex-col gap-1 p-3")
      .children(
        h.p
          .class("px-2 pb-2 text-xs font-semibold uppercase tracking-wide text-muted-foreground")
          .children("LiSCA"),
        link("metadata", "Metadata", destination(FullstackRoute.Metadata({ search: {} }))),
        link("align", "Align", destination(FullstackRoute.Align({ search: {} }))),
        link("annotate", "Annotate", destination(FullstackRoute.Annotate({ search: {} }))),
        link("analysis", "Analysis", destination(FullstackRoute.Analysis({ search: {} }))),
        link("workspace", "Workspace", destination(FullstackRoute.Workspace({ search: {} }))),
        h.hr.class("my-2 border-border"),
        placeholderSections.map((section) =>
          h.span
            .key(section)
            .class("rounded px-2 py-1 text-sm text-muted-foreground/50")
            .attr("aria-disabled", "true")
            .attr("title", "Waiting for the native alignment, annotation, and task operations.")
            .children(section),
        ),
      ),
    topBar: h.div.class("flex h-full items-center justify-between gap-4 px-2").children(
      h.span.class("text-sm font-medium").children("Fullstack product"),
      h.span
        .class("truncate text-xs text-muted-foreground")
        .attr("data-testid", "shell-workspace")
        .children(options.workspacePath ?? "No workspace selected"),
    ),
    ...(options.right === undefined ? {} : { right: options.right, rightWidthClass: "w-64" }),
    main: AppShell.MainScroll(h, {
      key: "product-main",
      class: "min-h-0 flex-1",
      contentClass: "items-center",
      children: options.children,
    }),
  });
}

import { Component } from "@effect/ui";
import { AsyncResult } from "effect/reactivity";
import { Html } from "@effect/ui/html";
import { Option, Schema } from "effect";

import { MetadataEditor } from "../components/metadata-editor";
import { ProductShell } from "../components/product-shell";
import { ReadAssayDocument, ReadWorkspaceOverview } from "../queries";

const optionalText = (value: string | null): string => value ?? "—";

export const MetadataPageNoDeps = Html.component({
  name: "MetadataPage",
  props: Schema.Struct({ workspacePath: Schema.String }),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    workspace: {
      query: ReadWorkspaceOverview,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
    assay: {
      query: ReadAssayDocument,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) => {
    const right = AsyncResult.match(h.queries.workspace, {
      onInitial: () => h.aside.class("p-4 text-sm text-muted-foreground").children("Reading…"),
      onFailure: (failure) =>
        h.aside.class("p-4 text-sm text-destructive").children(
          Option.match(AsyncResult.error(failure), {
            onNone: () => "The workspace could not be read.",
            onSome: (error) => error.reason,
          }),
        ),
      onSuccess: ({ value }) =>
        h.aside
          .class("flex flex-col gap-1 p-4 text-sm")
          .children(
            h.h2
              .class("text-xs font-semibold uppercase tracking-wide text-muted-foreground")
              .children("Workspace"),
            h.p.class("font-medium").children(value.stage),
            h.p.class("text-muted-foreground").children(`Assay ${optionalText(value.assayType)}`),
            h.p.class("text-muted-foreground").children(`${value.samples.length} samples`),
            h.p.class("text-muted-foreground").children(`${value.roiCount} ROIs`),
          ),
    });

    const content = AsyncResult.match(h.queries.assay, {
      onInitial: () =>
        h.main.class("page").children(h.p.class("status").children("Reading assay.json…")),
      onFailure: (failure) =>
        h.main.class("page").children(
          h.section
            .class("card error")
            .attr("role", "alert")
            .attr("data-testid", "assay-error")
            .children(
              h.h2("assay.json could not be read"),
              h.p.class("status").children(
                Option.match(AsyncResult.error(failure), {
                  onNone: () => "The host did not answer.",
                  onSome: (error) => error.reason,
                }),
              ),
            ),
        ),
      onSuccess: ({ value }) =>
        value.valid || value.json.trim() === ""
          ? MetadataEditor(h, {
              key: `metadata-editor:${h.props.workspacePath}`,
              props: { workspacePath: h.props.workspacePath, document: value },
            })
          : h.main.class("page").children(
              h.section
                .class("card error")
                .attr("role", "alert")
                .attr("data-testid", "assay-error")
                .children(
                  h.h2("assay.json needs attention before it can be edited"),
                  h.ul
                    .class("list-disc pl-5")
                    .children(value.errors.map((error) => h.li.children(error))),
                  h.pre.class("overflow-auto text-xs").children(value.json),
                ),
            ),
    });

    return ProductShell(h, {
      active: "metadata",
      workspacePath: h.props.workspacePath,
      right,
      children: content,
    });
  },
});

export const MetadataPage = MetadataPageNoDeps.pipe(
  Component.provide([ReadWorkspaceOverview.layer, ReadAssayDocument.layer]),
);

import { Component } from "@effect/ui";
import { AsyncResult } from "effect/reactivity";
import { Html } from "@effect/ui/html";
import { Option, Schema } from "effect";

import { MetadataEditor } from "../components/metadata-editor";
import { ProductShell } from "../components/product-shell";
import { documentFromJson } from "../metadata";
import { ReadAssayDocument } from "../queries";
import { SelectableAssay } from "../routes";

export const MetadataPageNoDeps = Html.component({
  name: "MetadataPage",
  props: Schema.Struct({
    workspacePath: Schema.NullOr(Schema.String),
    draftAssay: Schema.optional(SelectableAssay),
  }),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    assay: {
      query: ReadAssayDocument,
      args: ({ props }) =>
        props.workspacePath === null ? undefined : { workspacePath: props.workspacePath },
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) => {
    const workspacePath = h.props.workspacePath;
    if (workspacePath === null) {
      return MetadataEditor(h, {
        key: "metadata-draft",
        props: {
          workspacePath: "",
          document: documentFromJson("", ""),
          ...(h.props.draftAssay === undefined ? {} : { draftAssay: h.props.draftAssay }),
        },
      });
    }

    return AsyncResult.match(h.queries.assay, {
      onInitial: () =>
        ProductShell(h, {
          active: "metadata",
          workspacePath,
          children: h.p.class("px-8 py-10 text-muted-foreground").children("Reading assay.json…"),
        }),
      onFailure: (failure) =>
        ProductShell(h, {
          active: "metadata",
          workspacePath,
          children: h.section
            .class("w-full max-w-[52rem] space-y-3 px-8 py-10 text-destructive")
            .attr("role", "alert")
            .attr("data-testid", "assay-error")
            .children(
              h.h2("assay.json could not be read"),
              h.p.children(
                Option.match(AsyncResult.error(failure), {
                  onNone: () => "The host did not answer.",
                  onSome: (error) => error.reason,
                }),
              ),
            ),
        }),
      onSuccess: ({ value }) =>
        value.valid || value.json.trim() === ""
          ? MetadataEditor(h, {
              key: `metadata-editor:${workspacePath}`,
              props: { workspacePath, document: value },
            })
          : ProductShell(h, {
              active: "metadata",
              workspacePath,
              children: h.section
                .class("w-full max-w-[52rem] space-y-3 px-8 py-10 text-destructive")
                .attr("role", "alert")
                .attr("data-testid", "assay-error")
                .children(
                  h.h2("assay.json needs attention before it can be edited"),
                  h.ul
                    .class("list-disc pl-5")
                    .children(value.errors.map((error) => h.li.children(error))),
                  h.pre.class("overflow-auto text-xs").children(value.json),
                ),
            }),
    });
  },
});

export const MetadataPage = MetadataPageNoDeps.pipe(Component.provide(ReadAssayDocument.layer));

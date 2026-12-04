import { Component } from "@effect/ui";
import { AsyncResult } from "effect/reactivity";
import { Html } from "@effect/ui/html";
import { Option, Schema } from "effect";

import { ProductShell } from "../components/product-shell";
import { ReadWorkspaceOverview } from "../queries";
import { PRODUCT_ROUTES } from "../routes";

const listPositions = (positions: ReadonlyArray<number>): string =>
  positions.length === 0 ? "none" : positions.join(", ");

const optionalText = (value: string | null): string => value ?? "—";

export const WorkspacePageNoDeps = Html.component({
  name: "WorkspacePage",
  props: Schema.Struct({ workspacePath: Schema.NullOr(Schema.String) }),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    report: {
      query: ReadWorkspaceOverview,
      args: ({ props }) =>
        props.workspacePath === null ? undefined : { workspacePath: props.workspacePath },
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) => {
    const row = (label: string, value: string) =>
      h.div
        .class("row")
        .children(h.dt.class("row-label").children(label), h.dd.class("row-value").children(value));

    return ProductShell(h, {
      active: "workspace",
      workspacePath: h.props.workspacePath ?? undefined,
      children:
        h.props.workspacePath === null
          ? h.main
              .class("page")
              .children(
                h.header
                  .class("masthead")
                  .children(
                    h.p.class("eyebrow").children("LiSCA native fullstack"),
                    h.h1("Workspace preview"),
                  ),
                h.section
                  .class("card")
                  .children(
                    h.h2("Open a workspace"),
                    h.p
                      .class("status")
                      .children(
                        "Add ?workspace=<absolute path> to this page's URL. The native core reads the workspace through @lisca/native.",
                      ),
                  ),
              )
          : AsyncResult.match(h.queries.report, {
              onInitial: () =>
                h.main.class("page").children(h.p.class("status").children("Reading workspace…")),
              onFailure: (failure) =>
                h.main.class("page").children(
                  h.section
                    .class("card error")
                    .attr("role", "alert")
                    .attr("data-testid", "workspace-error")
                    .children(
                      h.h2("This workspace could not be read"),
                      h.p.class("status").children(
                        Option.match(AsyncResult.error(failure), {
                          onNone: () => "The native core did not answer.",
                          onSome: (error) => error.reason,
                        }),
                      ),
                    ),
                ),
              onSuccess: ({ value }) =>
                h.main.class("page").children(
                  h.div.class("stack").children(
                    value.assayError === null
                      ? null
                      : h.section
                          .class("card warning")
                          .attr("data-testid", "assay-warning")
                          .children(h.h2("assay.json is incomplete"), h.p(value.assayError)),
                    h.section
                      .class("card")
                      .attr("data-testid", "workspace-report")
                      .children(
                        h.h2("Workspace"),
                        h.dl
                          .class("rows")
                          .children(
                            row("Path", value.workspacePath),
                            row("Stage", value.stage),
                            row("Aligned positions", listPositions(value.alignedPositions)),
                            row("ROI positions", listPositions(value.roiPositions)),
                            row("ROIs", String(value.roiCount)),
                            row("Annotations", value.hasAnnotations ? "yes" : "no"),
                            row("Analysis", value.hasAnalysis ? "yes" : "no"),
                          ),
                      ),
                    h.section
                      .class("card")
                      .attr("data-testid", "assay-report")
                      .children(
                        h.h2("Assay"),
                        h.dl
                          .class("rows")
                          .children(
                            row("Type", optionalText(value.assayType)),
                            row("Name", optionalText(value.assayName)),
                            row(
                              "Interval",
                              value.intervalSeconds === null ? "—" : `${value.intervalSeconds} s`,
                            ),
                            row("Source", optionalText(value.sourceKind)),
                            row("Source path", optionalText(value.sourcePath)),
                            row(
                              "Samples",
                              value.samples.length === 0
                                ? "none"
                                : value.samples
                                    .map(
                                      (sample) => `${sample.name} (positions ${sample.positions})`,
                                    )
                                    .join(", "),
                            ),
                          ),
                      ),
                    h.p
                      .class("status")
                      .children(
                        h.a
                          .attr(
                            "href",
                            `${PRODUCT_ROUTES.metadata}?workspace=${encodeURIComponent(value.workspacePath)}`,
                          )
                          .children("Edit Metadata →"),
                      ),
                  ),
                ),
            }),
    });
  },
});

export const WorkspacePage = WorkspacePageNoDeps.pipe(
  Component.provide([ReadWorkspaceOverview.layer]),
);

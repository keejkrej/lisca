import { Component, Head } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Option, Schema } from "effect";
import { AsyncResult } from "effect/reactivity";

import { ReadWorkspaceReport } from "../queries/read-workspace-report";

const listPositions = (positions: ReadonlyArray<number>): string =>
  positions.length === 0 ? "none" : positions.join(", ");

const optionalText = (value: string | null): string => value ?? "—";

/**
 * The slice's one page: a workspace, its assay, and the stage the native core
 * found, rendered from real `@lisca/native` data.
 *
 * It is server-rendered only in this slice; it has no Commands and no
 * Subscriptions, so hydration has nothing to adopt yet.
 */
export const NativeWorkspacePageNoDeps = Html.component({
  name: "NativeWorkspacePage",
  props: Schema.Struct({ workspacePath: Schema.String }),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    report: {
      query: ReadWorkspaceReport,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  head: ({ props }) => [Head.title(`Workspace · ${props.workspacePath}`)],
  view: (h) => {
    const row = (label: string, value: string) =>
      h.div
        .class("row")
        .children(h.dt.class("row-label").children(label), h.dd.class("row-value").children(value));

    return h.main.class("page").children(
      h.header
        .class("masthead")
        .children(
          h.p.class("eyebrow").children("LiSCA native fullstack"),
          h.h1("Workspace preview"),
        ),
      AsyncResult.match(h.queries.report, {
        onInitial: () => h.p.class("status").children("Reading workspace…"),
        onFailure: (failure) =>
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
        onSuccess: ({ value }) =>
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
                            .map((sample) => `${sample.name} (positions ${sample.positions})`)
                            .join(", "),
                    ),
                  ),
              ),
          ),
      }),
    );
  },
});

/** The page with its query Layer provided; it requires the `WorkspaceReader` port. */
export const NativeWorkspacePage = NativeWorkspacePageNoDeps.pipe(
  Component.provide([ReadWorkspaceReport.layer]),
);

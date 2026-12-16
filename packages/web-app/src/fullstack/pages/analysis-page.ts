import { Component, Subscription } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  collectResultPlots,
  EMPTY_EXCLUDED_ROIS,
  groupResultPlots,
  inferResultAssayKind,
  isRoiExcluded,
  isSharedYPlot,
  parseExcludedRois,
  resultSectionInstruction,
  RESULT_PLOT_SECTIONS,
  resultGridColumns,
  resultSectionLabel,
  sampleFolderFromResultPath,
  UNCLIPPED_Y_NOTE,
  visibleResultPlotSections,
  withRoiExcluded,
  withRoiIncluded,
  type ExcludedRoisDocument,
  type ResultAssayKind,
  type ResultPlot,
  type ResultPlotSection,
} from "@lisca/analysis";
import { Button } from "@lisca/ui/button";
import { Input } from "@lisca/ui/input";
import { PanelSection, RailControlStack, RailSectionStack } from "@lisca/ui/patterns";
import { AppShell, dockToolLabel, keyboardShortcutsSubscription } from "@lisca/ui/shell";
import { analysisBarFraction, clampAnalysisPercent } from "@lisca/utils";
import { Effect, Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import { AnalysisMessage } from "../analysis-messages";
import { ExportResultsPdf, SaveExcludedRois, analysisFileUrl } from "../analysis-commands";
import {
  ReadAnalysisLatest,
  ReadAnalysisManifest,
  ReadAnalysisResults,
  ReadExcludedRois,
} from "../analysis-queries";
import { ReadRoiWorkspace } from "../annotate-queries";
import { FullstackApi } from "../api";
import { ProductExpertMode, ProductShell } from "../components/product-shell";
import {
  StageMessage,
  missingData,
  noAssay,
  type StageMessageOptions,
} from "../components/stage-message";
import { idleAnalysisRail, AnalysisSummary } from "../components/idle-stage-shell";
import { ReadAssayDocument } from "../queries";
import {
  type AnalysisFile,
  type AnalysisManifest,
  type AnalysisProgress,
  type RoiWorkspaceScan,
} from "../types";

const AnalysisModelSchema = Schema.Struct({
  progress: Schema.NullOr(Schema.Unknown),
  notice: Schema.String,
  resultSection: Schema.NullOr(Schema.Literals(RESULT_PLOT_SECTIONS)),
  exportingPdf: Schema.Boolean,
  excludedRois: Schema.Unknown,
  inspectorSample: Schema.String,
  inspectorPos: Schema.Number,
  inspectorRoi: Schema.Number,
  unclippedY: Schema.Boolean,
});

const currentExcludedRois = (model: unknown, queried: unknown): ExcludedRoisDocument => {
  const fromModel = parseExcludedRois(model);
  return fromModel.excluded.length > 0 ? fromModel : parseExcludedRois(queried);
};

const isTerminal = (status: string) =>
  ["completed", "error", "cancelled", "dismissed"].includes(status);

const availableFiles = (
  manifest: AsyncResult.AsyncResult<unknown, unknown>,
  results: AsyncResult.AsyncResult<unknown, unknown>,
  progress: AnalysisProgress | null,
): readonly AnalysisFile[] => {
  if (progress?.status === "completed" && progress.resultFiles.length > 0) {
    return progress.resultFiles;
  }
  const files = (Option.getOrNull(AsyncResult.value(manifest)) as AnalysisManifest | null)?.files;
  return files && files.length > 0
    ? files
    : ((Option.getOrNull(AsyncResult.value(results)) as AnalysisProgress | null)?.resultFiles ??
        []);
};

const ResultFileLink = <M>(h: Html.H<M>, workspacePath: string, path: string) =>
  h.a
    .attr("href", analysisFileUrl(workspacePath, path))
    .attr("target", "_blank")
    .attr("rel", "noopener");

function AnalysisPlotGallery<M>(
  h: Html.H<M>,
  workspacePath: string,
  section: ResultPlotSection,
  plots: ResultPlot[],
  assay: ResultAssayKind,
  onSelectSample?: ((sample: string) => M) | undefined,
) {
  const groups = groupResultPlots(plots);
  const instruction = resultSectionInstruction(section, assay);
  return h.div
    .class("flex min-h-0 w-full flex-1 flex-col")
    .attr("data-testid", "analysis-gallery")
    .children(
      h.h2
        .class("mb-2 text-2xl font-semibold leading-8 tracking-[-0.02em] text-foreground")
        .children(resultSectionLabel(section)),
      h.p
        .class("mb-6 max-w-3xl text-sm leading-relaxed text-muted-foreground")
        .attr("data-testid", "analysis-section-instruction")
        .children(instruction),
      h.div.class("flex flex-col gap-10 pb-8").children(
        groups.map((group, groupIndex) =>
          h.section
            .key(group.plots[0]?.path ?? group.title)
            .class("flex flex-col gap-3")
            .children(
              h.h3.class("text-sm font-semibold leading-5 text-foreground").children(group.title),
              h.div
                .class("grid gap-4")
                .style({
                  gridTemplateColumns: `repeat(${resultGridColumns(group.plots.length, group.layout)}, minmax(0, 1fr))`,
                })
                .children(
                  group.plots.map((plot, index) =>
                    h.figure
                      .key(plot.path)
                      .class("flex min-w-0 flex-col gap-1.5")
                      .children(
                        h.figcaption
                          .class("truncate text-xs font-medium leading-4 text-muted-foreground")
                          .children(group.labels[index] ?? ""),
                        ResultFileLink(h, workspacePath, plot.path).children(
                          h.img
                            .attr("alt", plot.title)
                            .attr("decoding", "async")
                            .attr("loading", groupIndex === 0 ? "eager" : "lazy")
                            .attr("src", analysisFileUrl(workspacePath, plot.path))
                            .class("h-auto w-full bg-white object-contain"),
                        ),
                        onSelectSample === undefined
                          ? undefined
                          : Button(h, {
                              size: "sm",
                              variant: "ghost",
                              onPress: onSelectSample(sampleFolderFromResultPath(plot.path) ?? ""),
                            })
                              .attr("data-testid", "inspect-sample")
                              .children("Inspect sample traces"),
                      ),
                  ),
                ),
            ),
        ),
      ),
    );
}

const AnalysisResultsNoDeps = Html.component({
  name: "AnalysisResults",
  props: Schema.Struct({ workspacePath: Schema.String, assayType: Schema.String }),
  reads: { expertMode: { owner: ProductExpertMode, optional: true } },
  model: AnalysisModelSchema,
  message: AnalysisMessage,
  restore: (model) => ({ ...model, exportingPdf: false }),
  queries: {
    latest: {
      query: ReadAnalysisLatest,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
    results: {
      query: ReadAnalysisResults,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
    manifest: {
      query: ReadAnalysisManifest,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
    excludedRois: {
      query: ReadExcludedRois,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
    roiScan: {
      query: ReadRoiWorkspace,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
  },
}).make({
  init: () => ({
    progress: null,
    notice: "",
    resultSection: null,
    exportingPdf: false,
    excludedRois: EMPTY_EXCLUDED_ROIS,
    inspectorSample: "",
    inspectorPos: 0,
    inspectorRoi: 0,
    unclippedY: false,
  }),
  update: {
    Progressed: ($, { progress }) => $.evolve({ progress }),
    ProgressFailed: ($, { reason }) => $.evolve({ notice: reason }),
    ResultSectionSelected: ($, { section }) => $.evolve({ resultSection: section }),
    ExportPdfRequested: ($) => {
      const plots = collectResultPlots([
        ...availableFiles(
          $.queries.manifest,
          $.queries.results,
          $.model.progress as AnalysisProgress | null,
        ),
      ]);
      return $.model.exportingPdf || plots.length === 0
        ? $.model
        : $.evolve({ exportingPdf: true, notice: "Preparing results.pdf…" }).run(
            ExportResultsPdf.make({ workspacePath: $.props.workspacePath, plots }),
          );
    },
    ExportPdfFinished: ($, { notice }) => $.evolve({ exportingPdf: false, notice }),
    ExcludedRoisLoaded: ($, { document }) =>
      $.evolve({ excludedRois: parseExcludedRois(document), notice: "Excluded ROIs saved." }),
    ExcludedRoisFailed: ($, { reason }) => $.evolve({ notice: reason }),
    InspectorSampleSelected: ($, { sample }) => $.evolve({ inspectorSample: sample }),
    InspectorPosChanged: ($, { pos }) =>
      $.evolve({ inspectorPos: Number.isFinite(pos) ? Math.max(0, Math.trunc(pos)) : 0 }),
    InspectorRoiChanged: ($, { roi }) =>
      $.evolve({ inspectorRoi: Number.isFinite(roi) ? Math.max(0, Math.trunc(roi)) : 0 }),
    ToggleInspectorRoiExclusion: ($) => {
      const doc = currentExcludedRois(
        $.model.excludedRois,
        Option.getOrNull(AsyncResult.value($.queries.excludedRois)),
      );
      const fallbackSample =
        [
          ...availableFiles(
            $.queries.manifest,
            $.queries.results,
            $.model.progress as AnalysisProgress | null,
          ),
        ]
          .map((file) => sampleFolderFromResultPath(file.path))
          .find((sample) => sample !== undefined) ?? "";
      const entry = {
        sample: $.model.inspectorSample === "" ? fallbackSample : $.model.inspectorSample,
        pos: $.model.inspectorPos,
        roi: $.model.inspectorRoi,
      };
      if (entry.sample === "") return $.evolve({ notice: "Pick a sample first." });
      const next = isRoiExcluded(doc, entry)
        ? withRoiIncluded(doc, entry)
        : withRoiExcluded(doc, entry);
      return $.evolve({ excludedRois: next }).run(
        SaveExcludedRois.make({ workspacePath: $.props.workspacePath, document: next }),
      );
    },
    IncludeRoiRequested: ($, { sample, pos, roi }) => {
      const doc = currentExcludedRois(
        $.model.excludedRois,
        Option.getOrNull(AsyncResult.value($.queries.excludedRois)),
      );
      const next = withRoiIncluded(doc, { sample, pos, roi });
      return $.evolve({ excludedRois: next }).run(
        SaveExcludedRois.make({ workspacePath: $.props.workspacePath, document: next }),
      );
    },
    UnclippedYToggled: ($) => $.evolve({ unclippedY: !$.model.unclippedY }),
    Notice: ($, { text }) => $.evolve({ notice: text }),
  },
  subscriptions: ($) => [
    Subscription.make("analysis-watch", $.props.workspacePath, (workspacePath) =>
      Stream.unwrap(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          return Stream.tick("1500 millis").pipe(
            Stream.mapEffect(() => api.analysisLatest(workspacePath)),
            Stream.filter((progress): progress is AnalysisProgress => progress !== null),
            Stream.map((progress) => AnalysisMessage.Progressed({ progress })),
            Stream.catch((error) =>
              Stream.make(AnalysisMessage.ProgressFailed({ reason: error.reason })),
            ),
          );
        }),
      ),
    ),
    keyboardShortcutsSubscription(
      visibleResultPlotSections(
        collectResultPlots([
          ...availableFiles(
            $.queries.manifest,
            $.queries.results,
            $.model.progress as AnalysisProgress | null,
          ),
        ]),
      ).map((section, index) => ({
        id: `analysis-view-${section}`,
        key: String(index + 1),
        message: AnalysisMessage.ResultSectionSelected({ section }),
      })),
      { enabled: !$.model.exportingPdf },
    ),
  ],
  view: (h, model) => {
    const latest = AsyncResult.match(h.queries.latest, {
      onInitial: () => null as AnalysisProgress | null,
      onFailure: () => null as AnalysisProgress | null,
      onSuccess: ({ value }) => value as AnalysisProgress | null,
    });
    const progress = (model.progress as AnalysisProgress | null) ?? latest;
    const files = availableFiles(h.queries.manifest, h.queries.results, progress);
    const running = progress !== null && !isTerminal(progress.status);
    const fileRefs = [...files];
    const assay = inferResultAssayKind(fileRefs);
    const allPlots = collectResultPlots(fileRefs, assay);
    const plots = model.unclippedY
      ? allPlots.filter((plot) => !isSharedYPlot(plot.fileName))
      : allPlots;
    const queriedExcluded = AsyncResult.match(h.queries.excludedRois, {
      onInitial: () => null as ExcludedRoisDocument | null,
      onFailure: () => null as ExcludedRoisDocument | null,
      onSuccess: ({ value }) => parseExcludedRois(value),
    });
    const excludedDoc = currentExcludedRois(model.excludedRois, queriedExcluded);
    const samples = [
      ...new Set(
        fileRefs
          .map((file) => sampleFolderFromResultPath(file.path))
          .filter((sample): sample is string => sample !== undefined),
      ),
    ];
    const inspectorSample =
      model.inspectorSample === "" ? (samples[0] ?? "") : model.inspectorSample;
    const scan = AsyncResult.match(h.queries.roiScan, {
      onInitial: () => null as RoiWorkspaceScan | null,
      onFailure: () => null as RoiWorkspaceScan | null,
      onSuccess: ({ value }) => value as RoiWorkspaceScan,
    });
    const inspectorBox = scan?.positions
      .find((position) => position.pos === model.inspectorPos)
      ?.rois.find((box) => box.roi === model.inspectorRoi);
    const inspectorExcluded = isRoiExcluded(excludedDoc, {
      sample: inspectorSample,
      pos: model.inspectorPos,
      roi: model.inspectorRoi,
    });
    const sections = visibleResultPlotSections(plots);
    const selectedSection =
      model.resultSection !== null && sections.includes(model.resultSection)
        ? model.resultSection
        : sections[0];
    const expert = h.reads.expertMode?.enabled ?? false;
    const runStatus =
      progress !== null && (running || progress.status === "error")
        ? h.div
            .class("flex flex-col items-center gap-2 text-sm")
            .children(
              h.p.children(
                `${progress.stage} · ${Math.round(clampAnalysisPercent(progress.progress))}%`,
              ),
              progress.error
                ? h.p.class("text-destructive").children(progress.error)
                : progress.message,
              running
                ? h.progress
                    .attr("max", "1")
                    .attr("value", String(analysisBarFraction(progress.progress)))
                : undefined,
            )
        : undefined;
    const waiting = [h.queries.manifest, h.queries.results, h.queries.latest].some(
      (q) => q._tag === "Initial",
    );

    return ProductShell(h, {
      active: "analysis",
      workspacePath: h.props.workspacePath,
      showExpert: true,
      right: RailSectionStack(h).children(
        expert ? AnalysisSummary(h, h.props.assayType, files.length) : undefined,
        sections.length > 0
          ? PanelSection(h, {
              key: "analysis-view",
              appearance: "rail",
              title: "View",
              children: RailControlStack(h).children(
                sections.map((section, index) =>
                  Button(h, {
                    class:
                      "h-auto min-h-7 w-full justify-center whitespace-normal py-1 text-center leading-4",
                    size: "sm",
                    type: "button",
                    variant: section === selectedSection ? "selected" : "outline",
                    onPress: AnalysisMessage.ResultSectionSelected({ section }),
                  })
                    .key(section)
                    .attr("aria-pressed", section === selectedSection ? "true" : "false")
                    .attr("data-plot-section", section)
                    .children(dockToolLabel(resultSectionLabel(section), index)),
                ),
              ),
            })
          : undefined,
        PanelSection(h, {
          key: "analysis-action",
          appearance: "rail",
          title: "Action",
          children: RailControlStack(h).children(
            Button(h, {
              class: "w-full justify-center",
              disabled: selectedSection === undefined || model.exportingPdf,
              size: "sm",
              type: "button",
              onPress: AnalysisMessage.ExportPdfRequested(),
            }).children(model.exportingPdf ? "Saving PDF…" : "Save PDF"),
            model.notice === ""
              ? undefined
              : h.p
                  .class("text-xs text-muted-foreground")
                  .attr("data-testid", "analysis-notice")
                  .children(model.notice),
          ),
        }),
      ),
      main: AppShell.MainScroll(h, {
        key: "analysis-main-scroll",
        contentClass: "relative max-w-[1200px] px-6 py-8",
        children: h.div
          .class("relative flex min-h-full w-full flex-1 flex-col gap-6")
          .attr("data-testid", "analysis-page")
          .children(
            runStatus,
            selectedSection === undefined
              ? running
                ? undefined
                : waiting
                  ? StageMessage(h, { title: "Loading results…" })
                  : StageMessage(h, {
                      title: "No plots yet",
                      detail: "On Annotate, press Analyze. Finished plots appear here as images.",
                      action: "Annotate",
                      workspacePath: h.props.workspacePath,
                    })
              : AnalysisPlotGallery(
                  h,
                  h.props.workspacePath,
                  selectedSection,
                  plots.filter((plot) => plot.section === selectedSection),
                  assay,
                  selectedSection === "traces"
                    ? (sample) => AnalysisMessage.InspectorSampleSelected({ sample })
                    : undefined,
                ),
            selectedSection !== "traces" || !model.inspectorSample
              ? undefined
              : h.section
                  .class("flex flex-col gap-3 rounded-lg border border-border bg-paper p-4 text-sm")
                  .attr("data-testid", "traces-inspector")
                  .children(
                    h.h2.class("text-base font-semibold").children("Traces inspector"),
                    h.p
                      .class("text-xs text-muted-foreground")
                      .children(
                        "Pick a sample from a trace plot, enter its Position and ROI, check the crop in Annotate, then exclude it. Exclusions persist in analysis/excluded-rois.json and apply on the next analysis run.",
                      ),
                    h.div.class("flex flex-wrap items-end gap-2").children(
                      samples.map((sample) =>
                        Button(h, {
                          size: "sm",
                          variant: sample === inspectorSample ? "selected" : "outline",
                          onPress: AnalysisMessage.InspectorSampleSelected({ sample }),
                        })
                          .key(sample)
                          .children(sample),
                      ),
                      Input(h, {
                        ariaLabel: "Position",
                        value: String(model.inspectorPos),
                        onInput: (value) =>
                          AnalysisMessage.InspectorPosChanged({ pos: Number(value) || 0 }),
                      }),
                      Input(h, {
                        ariaLabel: "ROI",
                        value: String(model.inspectorRoi),
                        onInput: (value) =>
                          AnalysisMessage.InspectorRoiChanged({ roi: Number(value) || 0 }),
                      }),
                      Button(h, {
                        size: "sm",
                        variant: inspectorExcluded ? "outline" : "default",
                        onPress: AnalysisMessage.ToggleInspectorRoiExclusion(),
                      })
                        .attr("data-testid", "toggle-roi-exclusion")
                        .children(inspectorExcluded ? "Include ROI again" : "Exclude ROI"),
                      Button(h, {
                        size: "sm",
                        variant: model.unclippedY ? "selected" : "outline",
                        onPress: AnalysisMessage.UnclippedYToggled(),
                      })
                        .attr("data-testid", "unclipped-y-toggle")
                        .children("Unclipped y"),
                    ),
                    h.p.class("text-xs text-muted-foreground").children(UNCLIPPED_Y_NOTE),
                    inspectorBox === undefined
                      ? h.p
                          .class("text-xs text-muted-foreground")
                          .children("No cropped ROI found for this Position/ROI yet.")
                      : h.p
                          .class("text-xs text-muted-foreground")
                          .children(
                            `ROI crop: ${inspectorBox.fileName} · box ${inspectorBox.x},${inspectorBox.y} ${inspectorBox.w}x${inspectorBox.h}`,
                          ),
                    h.a
                      .attr(
                        "href",
                        `/annotate?workspace=${encodeURIComponent(h.props.workspacePath)}&pos=${model.inspectorPos}&roi=${model.inspectorRoi}`,
                      )
                      .attr("data-testid", "open-annotate")
                      .class("text-xs underline underline-offset-2")
                      .children(
                        `Open Pos${model.inspectorPos} · ROI ${model.inspectorRoi} in Annotate`,
                      ),
                    excludedDoc.excluded.length === 0
                      ? h.p.class("text-xs text-muted-foreground").children("No ROIs excluded.")
                      : h.ul.class("flex flex-col gap-1").children(
                          excludedDoc.excluded.map((entry) =>
                            h.li
                              .key(`${entry.sample}|${entry.pos}|${entry.roi}`)
                              .class("flex items-center justify-between gap-2")
                              .children(
                                h.span
                                  .class("text-xs")
                                  .children(`${entry.sample} · Pos${entry.pos} · ROI ${entry.roi}`),
                                Button(h, {
                                  size: "sm",
                                  variant: "ghost",
                                  onPress: AnalysisMessage.IncludeRoiRequested({
                                    sample: entry.sample,
                                    pos: entry.pos,
                                    roi: entry.roi,
                                  }),
                                }).children("Include"),
                              ),
                          ),
                        ),
                  ),
            !expert || files.length === 0
              ? undefined
              : h.details
                  .class("rounded-lg border border-border bg-paper p-4 text-sm")
                  .attr("data-testid", "analysis-results")
                  .children(
                    h.summary.class("cursor-pointer font-semibold").children("Result files"),
                    h.ul
                      .class("flex flex-col gap-1")
                      .children(
                        files.map((file: AnalysisFile) =>
                          h.li
                            .key(file.path)
                            .children(
                              ResultFileLink(h, h.props.workspacePath, file.path)
                                .attr("data-result-kind", file.kind)
                                .class("underline underline-offset-2")
                                .children(file.fileName),
                            ),
                        ),
                      ),
                  ),
          ),
      }),
    });
  },
});

const AnalysisResults = AnalysisResultsNoDeps.pipe(
  Component.provide([
    ReadAnalysisLatest.layer,
    ReadAnalysisResults.layer,
    ReadAnalysisManifest.layer,
    ReadExcludedRois.layer,
    ReadRoiWorkspace.layer,
    SaveExcludedRois.layer,
    ExportResultsPdf.layer,
  ]),
);

export const AnalysisPageNoDeps = Html.component({
  name: "AnalysisPage",
  props: Schema.Struct({ workspacePath: Schema.String }),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    assay: {
      query: ReadAssayDocument,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) => {
    const workspacePath = h.props.workspacePath;
    const placeholder = (message: StageMessageOptions) =>
      ProductShell(h, {
        active: "analysis",
        workspacePath,
        showExpert: true,
        contentClass: "h-full items-center justify-center",
        right: idleAnalysisRail(h),
        children: StageMessage(h, { ...message, workspacePath }),
      });
    return AsyncResult.match(h.queries.assay, {
      onInitial: () => placeholder({ title: "Reading assay.json…" }),
      onFailure: () => placeholder(missingData),
      onSuccess: ({ value }) =>
        value.valid && value.summary
          ? AnalysisResults(h, {
              key: workspacePath,
              props: { workspacePath, assayType: value.summary.type },
            })
          : placeholder(noAssay("analysis")),
    });
  },
});
export const AnalysisPage = AnalysisPageNoDeps.pipe(Component.provide(ReadAssayDocument.layer));

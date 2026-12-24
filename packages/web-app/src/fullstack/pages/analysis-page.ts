import { Component, Subscription } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  collectResultPlots,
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
  type ResultAssayKind,
  type ResultPlot,
  type ResultPlotSection,
} from "@lisca/analysis";
import { Button } from "@lisca/ui/button";
import { Field, FieldLabel } from "@lisca/ui/field";
import { Input } from "@lisca/ui/input";
import { PanelSection, RailControlStack, RailSectionStack } from "@lisca/ui/patterns";
import { AppShell, dockToolLabel, keyboardShortcutsSubscription } from "@lisca/ui/shell";
import { analysisBarFraction, clampAnalysisPercent } from "@lisca/utils";
import { Effect, Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import { AnalysisMessage } from "../analysis-messages";
import { ExportResultsPdf, SaveExcludedRois, analysisFileUrl } from "../analysis-commands";
import { ReadAnalysisLatest, ReadExcludedRois } from "../analysis-queries";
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
import { measuredTrace } from "../trace-inspector";
import {
  type AnalysisFile,
  parseCropIndex,
  sampleOwnsPosition,
  type AnalysisProgress,
  type RoiWorkspaceScan,
} from "../types";

const AnalysisModelSchema = Schema.Struct({
  progress: Schema.NullOr(Schema.Unknown),
  polled: Schema.Boolean,
  pollError: Schema.String,
  notice: Schema.String,
  resultSection: Schema.NullOr(Schema.Literals(RESULT_PLOT_SECTIONS)),
  exportingPdf: Schema.Boolean,
  savingExclusions: Schema.Boolean,
  inspectorSample: Schema.String,
  inspectorPos: Schema.String,
  inspectorRoi: Schema.String,
  unclippedY: Schema.Boolean,
});

const isTerminal = (status: string) =>
  ["completed", "error", "cancelled", "dismissed"].includes(status);

type AnalysisQueries = {
  readonly latest: AsyncResult.AsyncResult<unknown, { readonly reason: string }>;
};

// Latest also represents historical projects with a synthetic completed run.
// A null response means no published result, even if an old manifest was cached.
const analysisState = (
  model: typeof AnalysisModelSchema.Type,
  { latest }: AnalysisQueries,
): { progress: AnalysisProgress | null; files: readonly AnalysisFile[]; error: string } => {
  const error =
    model.pollError ||
    (!model.polled && AsyncResult.isFailure(latest)
      ? (Option.getOrNull(AsyncResult.error(latest))?.reason ?? "Could not read analysis progress.")
      : "");
  if (error || (!model.polled && !AsyncResult.isSuccess(latest))) {
    return { progress: null, files: [], error };
  }
  const progress = (
    model.polled ? model.progress : Option.getOrNull(AsyncResult.value(latest))
  ) as AnalysisProgress | null;
  return { progress, files: progress?.status === "completed" ? progress.resultFiles : [], error };
};

const inspectorEntry = (model: typeof AnalysisModelSchema.Type) => {
  const pos = parseCropIndex(model.inspectorPos);
  const roi = parseCropIndex(model.inspectorRoi);
  return pos === null || roi === null ? undefined : { sample: model.inspectorSample, pos, roi };
};

const inspectorCrop = (
  query: AsyncResult.AsyncResult<unknown, unknown>,
  pos: number,
  roi: number,
) => {
  if (!AsyncResult.isSuccess(query)) return undefined;
  const positions = (query.value as RoiWorkspaceScan).positions.filter(
    (position) => position.pos === pos,
  );
  if (positions.length !== 1) return undefined;
  const position = positions[0]!;
  const boxes = position.rois.filter((box) => box.roi === roi);
  return boxes.length === 1 ? { position, box: boxes[0]! } : undefined;
};

const ResultFileLink = <M>(h: Html.H<M>, workspacePath: string, path: string, requestId?: string) =>
  h.a
    .attr("href", analysisFileUrl(workspacePath, path, requestId))
    .attr("target", "_blank")
    .attr("rel", "noopener");

function AnalysisPlotGallery<M>(
  h: Html.H<M>,
  workspacePath: string,
  section: ResultPlotSection,
  plots: ResultPlot[],
  assay: ResultAssayKind,
  requestId: string | undefined,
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
                        ResultFileLink(h, workspacePath, plot.path, requestId).children(
                          h.img
                            .attr("alt", plot.title)
                            .attr("decoding", "async")
                            .attr("loading", groupIndex === 0 ? "eager" : "lazy")
                            .attr("src", analysisFileUrl(workspacePath, plot.path, requestId))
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
  restore: (model) => ({
    ...model,
    progress: null,
    polled: false,
    pollError: "",
    notice: "",
    exportingPdf: false,
    savingExclusions: false,
  }),
  queries: {
    latest: {
      query: ReadAnalysisLatest,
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
    polled: false,
    pollError: "",
    notice: "",
    resultSection: null,
    exportingPdf: false,
    savingExclusions: false,
    inspectorSample: "",
    inspectorPos: "0",
    inspectorRoi: "0",
    unclippedY: false,
  }),
  update: {
    Progressed: ($, { progress }) => $.evolve({ progress, polled: true, pollError: "" }),
    ProgressFailed: ($, { reason }) => $.evolve({ pollError: reason }),
    ResultSectionSelected: ($, { section }) => $.evolve({ resultSection: section }),
    ExportPdfRequested: ($) => {
      const { progress, files } = analysisState($.model, $.queries);
      const plots = collectResultPlots([...files]);
      return $.model.exportingPdf || plots.length === 0
        ? $.model
        : $.evolve({ exportingPdf: true, notice: "Preparing results.pdf…" }).run(
            ExportResultsPdf.make({
              workspacePath: $.props.workspacePath,
              requestId: progress?.requestId,
              plots,
            }),
          );
    },
    ExportPdfFinished: ($, { notice }) => $.evolve({ exportingPdf: false, notice }),
    ExcludedRoisLoaded: ($) =>
      $.evolve({ savingExclusions: false, notice: "Excluded ROIs saved." }),
    ExcludedRoisFailed: ($, { reason }) => $.evolve({ savingExclusions: false, notice: reason }),
    InspectorSampleSelected: ($, { sample }) => $.evolve({ inspectorSample: sample }),
    InspectorPosChanged: ($, { pos }) => $.evolve({ inspectorPos: pos }),
    InspectorRoiChanged: ($, { roi }) => $.evolve({ inspectorRoi: roi }),
    ToggleInspectorRoiExclusion: ($) => {
      if ($.model.savingExclusions || !AsyncResult.isSuccess($.queries.excludedRois))
        return $.model;
      const doc = parseExcludedRois($.queries.excludedRois.value);
      const entry = inspectorEntry($.model);
      if (!entry) return $.evolve({ notice: "Choose an existing Position and ROI first." });
      const { progress, files } = analysisState($.model, $.queries);
      if (!files.some((file) => sampleFolderFromResultPath(file.path) === entry.sample))
        return $.evolve({ notice: "Pick a sample first." });
      const excluded = isRoiExcluded(doc, entry);
      if (!excluded && inspectorCrop($.queries.roiScan, entry.pos, entry.roi) === undefined)
        return $.evolve({ notice: "Choose an existing Position and ROI first." });
      if (
        !excluded &&
        progress?.samplePositions &&
        !sampleOwnsPosition(progress.samplePositions, entry.sample, entry.pos)
      )
        return $.evolve({
          notice: "This Position does not belong exclusively to the selected sample.",
        });
      const next = excluded ? withRoiIncluded(doc, entry) : withRoiExcluded(doc, entry);
      return $.evolve({ savingExclusions: true, notice: "Saving excluded ROIs…" }).run(
        SaveExcludedRois.make({
          workspacePath: $.props.workspacePath,
          document: next,
          expected: $.queries.excludedRois.value,
        }),
      );
    },
    IncludeRoiRequested: ($, { sample, pos, roi }) => {
      if ($.model.savingExclusions || !AsyncResult.isSuccess($.queries.excludedRois))
        return $.model;
      const doc = parseExcludedRois($.queries.excludedRois.value);
      const next = withRoiIncluded(doc, { sample, pos, roi });
      return $.evolve({ savingExclusions: true, notice: "Saving excluded ROIs…" }).run(
        SaveExcludedRois.make({
          workspacePath: $.props.workspacePath,
          document: next,
          expected: $.queries.excludedRois.value,
        }),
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
            Stream.mapEffect(() =>
              api.analysisLatest(workspacePath).pipe(
                Effect.match({
                  onSuccess: (progress) => AnalysisMessage.Progressed({ progress }),
                  onFailure: (error) => AnalysisMessage.ProgressFailed({ reason: error.reason }),
                }),
              ),
            ),
          );
        }),
      ),
    ),
    keyboardShortcutsSubscription(
      visibleResultPlotSections(
        collectResultPlots([...analysisState($.model, $.queries).files]),
      ).map((section, index) => ({
        id: `analysis-view-${section}`,
        key: String(index + 1),
        message: AnalysisMessage.ResultSectionSelected({ section }),
      })),
      { enabled: !$.model.exportingPdf },
    ),
  ],
  view: (h, model) => {
    const { progress, files, error } = analysisState(model, h.queries);
    const running = progress !== null && !isTerminal(progress.status);
    const fileRefs = [...files];
    const assay = inferResultAssayKind(fileRefs);
    const allPlots = collectResultPlots(fileRefs, assay);
    const plots = model.unclippedY
      ? allPlots.filter((plot) => !isSharedYPlot(plot.fileName))
      : allPlots;
    const exclusions = h.queries.excludedRois;
    const excludedDoc = AsyncResult.isSuccess(exclusions)
      ? parseExcludedRois(exclusions.value)
      : null;
    const canEditExclusions = excludedDoc !== null && !model.savingExclusions;
    const samples = [
      ...new Set(
        fileRefs
          .map((file) => sampleFolderFromResultPath(file.path))
          .filter((sample): sample is string => sample !== undefined),
      ),
    ];
    const selectedCrop = inspectorEntry(model);
    const crop =
      selectedCrop && inspectorCrop(h.queries.roiScan, selectedCrop.pos, selectedCrop.roi);
    const inspectorBox = crop?.box;
    const wrongSample =
      selectedCrop !== undefined &&
      progress?.samplePositions !== undefined &&
      !sampleOwnsPosition(progress.samplePositions, selectedCrop.sample, selectedCrop.pos);
    const inspectorExcluded =
      excludedDoc !== null &&
      selectedCrop !== undefined &&
      isRoiExcluded(excludedDoc, selectedCrop);
    const exclusionsList =
      excludedDoc === null
        ? h.p
            .class("text-xs text-muted-foreground")
            .children(
              AsyncResult.isFailure(exclusions)
                ? (Option.getOrNull(AsyncResult.error(exclusions))?.reason ??
                    "Could not read excluded ROIs.")
                : "Loading excluded ROIs…",
            )
        : excludedDoc.excluded.length === 0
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
                      disabled: !canEditExclusions,
                      onPress: AnalysisMessage.IncludeRoiRequested({
                        sample: entry.sample,
                        pos: entry.pos,
                        roi: entry.roi,
                      }),
                    }).children("Include"),
                  ),
              ),
            );
    const sections = visibleResultPlotSections(plots);
    const selectedSection =
      model.resultSection !== null && sections.includes(model.resultSection)
        ? model.resultSection
        : sections[0];
    const expert = h.reads.expertMode?.enabled ?? false;
    const runStatus =
      progress !== null && progress.status !== "completed"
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
    const waiting = !model.polled && AsyncResult.isInitial(h.queries.latest);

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
            error === ""
              ? undefined
              : h.p
                  .attr("role", "alert")
                  .class("text-xs text-destructive")
                  .children(`${error} Retrying…`),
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
            !running && selectedSection === undefined && (excludedDoc?.excluded.length ?? 0) > 0
              ? h.section
                  .class("flex flex-col gap-2")
                  .children(
                    h.h2.class("text-base font-semibold").children("Excluded ROIs"),
                    exclusionsList,
                  )
              : undefined,
            selectedSection === undefined
              ? running || error !== ""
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
                  progress?.requestId,
                  selectedSection === "traces"
                    ? (sample) => AnalysisMessage.InspectorSampleSelected({ sample })
                    : undefined,
                ),
            selectedSection !== "traces" || !samples.includes(model.inspectorSample)
              ? undefined
              : h.section
                  .class("flex flex-col gap-3 rounded-lg border border-border bg-paper p-4 text-sm")
                  .attr("data-testid", "traces-inspector")
                  .children(
                    h.h2.class("text-base font-semibold").children("Traces inspector"),
                    h.p
                      .class("text-xs text-muted-foreground")
                      .children(
                        "Enter the Position and ROI for this sample, then open the crop in Annotate to inspect the images. Excluding an ROI is optional and applies to the next analysis run.",
                      ),
                    h.div.class("flex flex-wrap items-end gap-2").children(
                      samples.map((sample) =>
                        Button(h, {
                          size: "sm",
                          variant: sample === model.inspectorSample ? "selected" : "outline",
                          onPress: AnalysisMessage.InspectorSampleSelected({ sample }),
                        })
                          .key(sample)
                          .children(sample),
                      ),
                      Field(h, { class: "w-24 gap-1" }).children(
                        FieldLabel(h, { for: "inspector-position" }).children("Position"),
                        Input(h, {
                          id: "inspector-position",
                          ariaLabel: "Position",
                          value: model.inspectorPos,
                          onInput: (pos) => AnalysisMessage.InspectorPosChanged({ pos }),
                        }),
                      ),
                      Field(h, { class: "w-24 gap-1" }).children(
                        FieldLabel(h, { for: "inspector-roi" }).children("ROI"),
                        Input(h, {
                          id: "inspector-roi",
                          ariaLabel: "ROI",
                          value: model.inspectorRoi,
                          onInput: (roi) => AnalysisMessage.InspectorRoiChanged({ roi }),
                        }),
                      ),
                      Button(h, {
                        size: "sm",
                        variant: "outline",
                        disabled:
                          !canEditExclusions ||
                          (!inspectorExcluded && (inspectorBox === undefined || wrongSample)),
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
                    wrongSample && inspectorBox
                      ? h.p
                          .class("text-xs text-destructive")
                          .attr("role", "alert")
                          .children(
                            "This Position does not belong exclusively to the selected sample. Choose a matching sample and Position.",
                          )
                      : undefined,
                    !selectedCrop || !crop || wrongSample
                      ? undefined
                      : !progress?.samplePositions
                        ? h.p
                            .class("text-xs text-muted-foreground")
                            .children(
                              "These results do not identify the sample for this crop. In Annotate, choose the Position and ROI manually.",
                            )
                        : h.props.assayType === "transfection" && assay === "transfection"
                          ? measuredTrace(
                              h,
                              h.props.workspacePath,
                              progress,
                              selectedCrop,
                              crop.position,
                            )
                          : h.a
                              .attr(
                                "href",
                                `/annotate?workspace=${encodeURIComponent(h.props.workspacePath)}&pos=${selectedCrop.pos}&roi=${selectedCrop.roi}`,
                              )
                              .attr("data-testid", "open-annotate")
                              .class("text-sm font-medium underline underline-offset-2")
                              .children(
                                `Open Pos${selectedCrop.pos} · ROI ${selectedCrop.roi} in Annotate`,
                              ),
                    exclusionsList,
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
                              ResultFileLink(
                                h,
                                h.props.workspacePath,
                                file.path,
                                progress?.requestId,
                              )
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

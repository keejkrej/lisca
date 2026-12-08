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
import {
  ExportResultsPdf,
  SaveExcludedRois,
  StartAnalysis,
  TaskCommand,
  analysisFileUrl,
} from "../analysis-commands";
import {
  ReadAnalysisLatest,
  ReadAnalysisManifest,
  ReadAnalysisResults,
  ReadExcludedRois,
  ReadTaskDetail,
  ReadTasks,
} from "../analysis-queries";
import { ReadRoiWorkspace } from "../annotate-queries";
import { FullstackApi } from "../api";
import { ProductShell } from "../components/product-shell";
import {
  type AnalysisFile,
  type AnalysisManifest,
  type AnalysisProgress,
  type RoiWorkspaceScan,
  type TaskSummary,
  type TaskDetail,
} from "../types";

const AnalysisModelSchema = Schema.Struct({
  progress: Schema.NullOr(Schema.Unknown),
  tasks: Schema.Array(Schema.Unknown),
  requestSeq: Schema.Number,
  requestId: Schema.NullOr(Schema.String),
  notice: Schema.String,
  selectedTaskId: Schema.NullOr(Schema.String),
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

export const AnalysisPageNoDeps = Html.component({
  name: "AnalysisPage",
  props: Schema.Struct({ workspacePath: Schema.String }),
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
    tasks: {
      query: ReadTasks,
      args: () => ({}),
    },
    taskDetail: {
      query: ReadTaskDetail,
      args: ({ model }) =>
        model.selectedTaskId === null ? undefined : { taskId: model.selectedTaskId },
    },
  },
}).make({
  init: () => ({
    progress: null,
    tasks: [],
    requestSeq: 0,
    requestId: null,
    notice: "",
    selectedTaskId: null,
    resultSection: null,
    exportingPdf: false,
    excludedRois: EMPTY_EXCLUDED_ROIS,
    inspectorSample: "",
    inspectorPos: 0,
    inspectorRoi: 0,
    unclippedY: false,
  }),
  update: {
    StartRequested: ($) => {
      const requestId = `analysis-${$.props.workspacePath.replaceAll("/", "-")}-${$.model.requestSeq}`;
      return $.evolve({
        requestSeq: $.model.requestSeq + 1,
        requestId,
        notice: "Starting analysis…",
      }).run(
        StartAnalysis.make({
          workspacePath: $.props.workspacePath,
          requestId,
        }),
      );
    },
    Started: ($, { progress }) => {
      const typed = progress as AnalysisProgress;
      return $.evolve({
        progress: typed,
        requestId: typed.requestId,
        notice: typed.message ?? `Analysis ${typed.status}.`,
      });
    },
    StartFailed: ($, { reason }) => $.evolve({ requestId: null, notice: reason }),
    Progressed: ($, { progress }) => {
      const typed = progress as AnalysisProgress;
      return $.evolve({
        progress: typed,
        notice:
          $.model.requestId === typed.requestId
            ? (typed.error ?? typed.message ?? `Analysis ${typed.status}.`)
            : $.model.notice,
      });
    },
    ProgressFailed: ($, { reason }) => $.evolve({ notice: reason }),
    TasksLoaded: ($, { tasks }) => $.evolve({ tasks: tasks as ReadonlyArray<TaskSummary> }),
    TasksFailed: ($, { reason }) => $.evolve({ notice: reason }),
    TaskCommandRequested: ($, { command, id }) =>
      $.evolve({ notice: `${command} requested.` }).run(TaskCommand.make({ command, id })),
    TaskCommandDone: ($, { detail }) => {
      const typed = detail as { readonly task?: TaskSummary };
      return $.evolve({ notice: typed.task ? `${typed.task.status}` : "Task updated." });
    },
    TaskCommandFailed: ($, { reason }) => $.evolve({ notice: reason }),
    SelectedTask: ($, { taskId }) => $.evolve({ selectedTaskId: taskId }),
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
    Subscription.make("analysis-tasks-watch", [], () =>
      Stream.unwrap(
        Effect.gen(function* () {
          const api = yield* FullstackApi;
          return Stream.tick("2000 millis").pipe(
            Stream.mapEffect(() => api.listTasks()),
            Stream.map((tasks) => AnalysisMessage.TasksLoaded({ tasks: [...tasks] })),
            Stream.catch((error) =>
              Stream.make(AnalysisMessage.TasksFailed({ reason: error.reason })),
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
    const queryTasks = AsyncResult.match(h.queries.tasks, {
      onInitial: () => [] as ReadonlyArray<TaskSummary>,
      onFailure: () => [] as ReadonlyArray<TaskSummary>,
      onSuccess: ({ value }) => value as ReadonlyArray<TaskSummary>,
    });
    const progress = (model.progress as AnalysisProgress | null) ?? latest;
    const tasks =
      (model.tasks as ReadonlyArray<TaskSummary>).length > 0
        ? (model.tasks as ReadonlyArray<TaskSummary>)
        : queryTasks;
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
    const runControls = RailControlStack(h).children(
      Button(h, {
        ariaLabel: "Start analysis",
        class: "w-full justify-center",
        disabled: running,
        size: "sm",
        onPress: AnalysisMessage.StartRequested(),
      }).children(running ? "Running…" : "Start analysis"),
      progress === null
        ? h.p.class("text-sm text-muted-foreground").children("No analysis has run yet.")
        : h.div
            .class("flex flex-col gap-1")
            .children(
              h.p
                .class("text-sm")
                .children(
                  `${progress.status} · ${progress.stage} · ${Math.round(clampAnalysisPercent(progress.progress))}%`,
                ),
              progress.message
                ? h.p.class("text-xs text-muted-foreground").children(progress.message)
                : undefined,
              progress.error
                ? h.p.class("text-xs text-destructive").children(progress.error)
                : undefined,
              h.progress
                .attr("max", "1")
                .attr("value", String(analysisBarFraction(progress.progress))),
            ),
    );

    return ProductShell(h, {
      active: "analysis",
      workspacePath: h.props.workspacePath,
      showExpert: false,
      right: RailSectionStack(h).children(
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
            selectedSection !== undefined
              ? Button(h, {
                  class: "w-full justify-center",
                  disabled: model.exportingPdf,
                  size: "sm",
                  type: "button",
                  onPress: AnalysisMessage.ExportPdfRequested(),
                }).children(model.exportingPdf ? "Saving PDF…" : "Save PDF")
              : runControls,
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
            selectedSection === undefined
              ? h.div
                  .class(
                    "flex min-h-0 flex-1 flex-col items-center justify-center gap-3 px-6 py-10 text-center",
                  )
                  .children(
                    h.p.class("font-medium text-foreground").children("No plots yet"),
                    h.p
                      .class("max-w-sm text-sm leading-relaxed text-muted-foreground")
                      .children("Finished plots appear here as images."),
                  )
              : AnalysisPlotGallery(
                  h,
                  h.props.workspacePath,
                  selectedSection,
                  plots.filter((plot) => plot.section === selectedSection),
                  assay,
                  (sample) => AnalysisMessage.InspectorSampleSelected({ sample }),
                ),
            selectedSection === undefined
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
            selectedSection === undefined
              ? undefined
              : h.details
                  .attr("open", running ? "" : undefined)
                  .class("flex flex-col gap-2 rounded-lg border border-border bg-paper p-4 text-sm")
                  .children(
                    h.summary.class("cursor-pointer font-semibold").children("Analysis run"),
                    runControls,
                  ),
            files.length === 0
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
            AsyncResult.match(h.queries.taskDetail, {
              onInitial: () =>
                model.selectedTaskId === null
                  ? undefined
                  : h.p.class("text-sm text-muted-foreground").children("Loading task…"),
              onFailure: (failure) =>
                h.p.class("text-sm text-destructive").children(
                  Option.match(AsyncResult.error(failure), {
                    onNone: () => "Task detail failed.",
                    onSome: (error) => error.reason,
                  }),
                ),
              onSuccess: ({ value }) => {
                const detail = value as TaskDetail;
                return h.section
                  .class("flex flex-col gap-2 rounded-lg border border-border bg-paper p-4")
                  .attr("data-testid", "analysis-task-detail")
                  .children(
                    h.h2
                      .class("text-lg font-semibold")
                      .children(`Task ${detail.task.kind} · ${detail.task.status}`),
                    h.p.class("text-xs text-muted-foreground").children(
                      Object.entries(detail.task.progress)
                        .map(([key, count]) => `${key} ${count}`)
                        .join(" · "),
                    ),
                    h.ul.class("flex flex-col gap-2").children(
                      detail.steps.map((step) =>
                        h.li
                          .key(step.stepId)
                          .class("rounded border border-border p-2")
                          .children(
                            h.div
                              .class("flex items-center justify-between gap-2")
                              .children(
                                h.span
                                  .class("text-sm font-medium")
                                  .children(`${step.stepKind} · ${step.status}`),
                                h.span
                                  .class("text-xs text-muted-foreground")
                                  .children(
                                    step.workProgress
                                      ? `${step.workProgress.completed}/${step.workProgress.total} ${step.workProgress.unit}`
                                      : "",
                                  ),
                              ),
                            step.attempts.some((attempt) => attempt.error)
                              ? h.p.class("text-xs text-destructive").children(
                                  step.attempts
                                    .map((attempt) => attempt.error?.message)
                                    .filter(Boolean)
                                    .join(" · "),
                                )
                              : undefined,
                            h.div.class("flex gap-2").children(
                              step.status === "running" || step.status === "queued"
                                ? Button(h, {
                                    variant: "outline",
                                    size: "sm",
                                    onPress: AnalysisMessage.TaskCommandRequested({
                                      command: "cancelStep",
                                      id: step.stepId,
                                    }),
                                  }).children("Cancel step")
                                : step.status === "failed"
                                  ? Button(h, {
                                      variant: "outline",
                                      size: "sm",
                                      onPress: AnalysisMessage.TaskCommandRequested({
                                        command: "retryStep",
                                        id: step.stepId,
                                      }),
                                    }).children("Retry step")
                                  : undefined,
                            ),
                          ),
                      ),
                    ),
                  );
              },
            }),
            tasks.length === 0
              ? undefined
              : h.section
                  .class("flex flex-col gap-2 rounded-lg border border-border bg-paper p-4")
                  .attr("data-testid", "analysis-tasks")
                  .children(
                    h.h2.class("text-lg font-semibold").children("Tasks"),
                    h.ul.class("flex flex-col gap-2").children(
                      tasks.map((task) => {
                        const work = task.workProgress;
                        return h.li
                          .key(task.taskId)
                          .class("flex flex-col gap-1 rounded border border-border p-2")
                          .children(
                            h.div
                              .class("flex items-center justify-between gap-2")
                              .children(
                                h.span
                                  .class("text-sm font-medium")
                                  .children(`${task.kind} · ${task.status}`),
                                h.span
                                  .class("text-xs text-muted-foreground")
                                  .children(`${task.progress.completed}/${task.progress.total}`),
                              ),
                            work
                              ? h.p
                                  .class("text-xs text-muted-foreground")
                                  .children(
                                    `${work.completed}/${work.total} ${work.unit}${work.phase ? ` · ${work.phase}` : ""}`,
                                  )
                              : undefined,
                            h.div.class("flex gap-2").children(
                              task.status === "running" || task.status === "queued"
                                ? Button(h, {
                                    variant: "outline",
                                    size: "sm",
                                    onPress: AnalysisMessage.TaskCommandRequested({
                                      command: "cancel",
                                      id: task.taskId,
                                    }),
                                  }).children("Cancel")
                                : Button(h, {
                                    variant: "outline",
                                    size: "sm",
                                    onPress: AnalysisMessage.TaskCommandRequested({
                                      command: "dismiss",
                                      id: task.taskId,
                                    }),
                                  }).children("Dismiss"),
                              Button(h, {
                                variant: "ghost",
                                size: "sm",
                                onPress: AnalysisMessage.SelectedTask({ taskId: task.taskId }),
                              }).children("Select"),
                            ),
                          );
                      }),
                    ),
                  ),
          ),
      }),
    });
  },
});

export const AnalysisPage = AnalysisPageNoDeps.pipe(
  Component.provide([
    ReadAnalysisLatest.layer,
    ReadAnalysisResults.layer,
    ReadAnalysisManifest.layer,
    ReadExcludedRois.layer,
    ReadRoiWorkspace.layer,
    ReadTasks.layer,
    ReadTaskDetail.layer,
    StartAnalysis.layer,
    SaveExcludedRois.layer,
    TaskCommand.layer,
    ExportResultsPdf.layer,
  ]),
);

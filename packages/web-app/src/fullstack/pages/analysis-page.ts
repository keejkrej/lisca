import { Component, Subscription } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Button } from "@lisca/ui/button";
import { analysisBarFraction, clampAnalysisPercent } from "@lisca/utils";
import { Effect, Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import { AnalysisMessage } from "../analysis-messages";
import { StartAnalysis, TaskCommand } from "../analysis-commands";
import { API_PREFIX } from "../routes";
import {
  ReadAnalysisLatest,
  ReadAnalysisManifest,
  ReadAnalysisResults,
  ReadTaskDetail,
  ReadTasks,
} from "../analysis-queries";
import { FullstackApi } from "../api";
import { ProductShell } from "../components/product-shell";
import { ReadAssayDocument, ReadWorkspaceOverview } from "../queries";
import {
  AnalysisUnavailable,
  TaskUnavailable,
  type AnalysisFile,
  type AnalysisManifest,
  type AnalysisProgress,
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
});

const isTerminal = (status: string) =>
  ["completed", "error", "cancelled", "dismissed"].includes(status);

const fileUrl = (workspacePath: string, path: string) =>
  `${API_PREFIX}/files?workspace=${encodeURIComponent(workspacePath)}&path=${encodeURIComponent(path)}`;

export const AnalysisPageNoDeps = Html.component({
  name: "AnalysisPage",
  props: Schema.Struct({ workspacePath: Schema.String }),
  model: AnalysisModelSchema,
  message: AnalysisMessage,
  queries: {
    workspace: {
      query: ReadWorkspaceOverview,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
    assay: {
      query: ReadAssayDocument,
      args: ({ props }) => ({ workspacePath: props.workspacePath }),
    },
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
        notice: typed.error ?? typed.message ?? `Analysis ${typed.status}.`,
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
  ],
  view: (h, model) => {
    const latest = AsyncResult.match(h.queries.latest, {
      onInitial: () => null as AnalysisProgress | null,
      onFailure: () => null as AnalysisProgress | null,
      onSuccess: ({ value }) => value as AnalysisProgress | null,
    });
    const results = AsyncResult.match(h.queries.results, {
      onInitial: () => null as AnalysisProgress | null,
      onFailure: () => null as AnalysisProgress | null,
      onSuccess: ({ value }) => value as AnalysisProgress | null,
    });
    const manifest = AsyncResult.match(h.queries.manifest, {
      onInitial: () => null as AnalysisManifest | null,
      onFailure: () => null as AnalysisManifest | null,
      onSuccess: ({ value }) => value as AnalysisManifest,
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
    const files = manifest?.files ?? results?.resultFiles ?? [];
    const running = progress !== null && !isTerminal(progress.status);
    const workspace = AsyncResult.match(h.queries.workspace, {
      onInitial: () => null,
      onFailure: () => null,
      onSuccess: ({ value }) => value,
    });

    return ProductShell(h, {
      active: "analysis",
      workspacePath: h.props.workspacePath,
      children: h.main
        .class("flex w-full max-w-[980px] flex-col gap-4 px-4 py-6 md:px-8")
        .attr("data-testid", "analysis-page")
        .children(
          h.header
            .class("flex flex-col gap-1")
            .children(
              h.p
                .class("text-xs uppercase tracking-wide text-muted-foreground")
                .children("LiSCA fullstack product"),
              h.h1.class("text-2xl font-semibold").children("Analysis & Tasks"),
              h.p
                .class("text-sm text-muted-foreground")
                .children(
                  workspace === null
                    ? h.props.workspacePath
                    : `${workspace.stage} · ${workspace.assayType ?? "assay"}`,
                ),
            ),
          h.section
            .class("flex flex-col gap-3 rounded-lg border border-border bg-paper p-4")
            .children(
              h.div.class("flex items-center justify-between gap-3").children(
                h.h2.class("text-lg font-semibold").children("Analysis run"),
                Button(h, {
                  ariaLabel: "Start analysis",
                  disabled: running,
                  onPress: AnalysisMessage.StartRequested(),
                }).children(running ? "Running…" : "Start analysis"),
              ),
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
              h.p
                .class("text-xs text-muted-foreground")
                .attr("data-testid", "analysis-notice")
                .children(model.notice),
            ),
          h.section
            .class("flex flex-col gap-2 rounded-lg border border-border bg-paper p-4")
            .attr("data-testid", "analysis-results")
            .children(
              h.h2.class("text-lg font-semibold").children("Results"),
              files.length === 0
                ? h.p.class("text-sm text-muted-foreground").children("No result files yet.")
                : h.ul
                    .class("flex flex-col gap-1")
                    .children(
                      files.map((file: AnalysisFile) =>
                        h.li
                          .key(file.path)
                          .children(
                            h.a
                              .attr("href", fileUrl(h.props.workspacePath, file.path))
                              .attr("data-result-kind", file.kind)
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
          h.section
            .class("flex flex-col gap-2 rounded-lg border border-border bg-paper p-4")
            .attr("data-testid", "analysis-tasks")
            .children(
              h.h2.class("text-lg font-semibold").children("Tasks"),
              tasks.length === 0
                ? h.p.class("text-sm text-muted-foreground").children("No tasks.")
                : h.ul.class("flex flex-col gap-2").children(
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
    });
  },
});

export const AnalysisPage = AnalysisPageNoDeps.pipe(
  Component.provide([
    ReadWorkspaceOverview.layer,
    ReadAssayDocument.layer,
    ReadAnalysisLatest.layer,
    ReadAnalysisResults.layer,
    ReadAnalysisManifest.layer,
    ReadTasks.layer,
    ReadTaskDetail.layer,
    StartAnalysis.layer,
    TaskCommand.layer,
  ]),
);

import { Command } from "@effect/ui";
import {
  RESULT_PLOT_SECTIONS,
  groupResultPlots,
  resultGridColumns,
  resultSectionLabel,
  visibleResultPlotSections,
} from "@lisca/analysis";
import { Effect, Schema } from "effect";

import { AnalysisMessage } from "./analysis-messages";
import { FullstackApi } from "./api";
import { API_PREFIX } from "./routes";

export const analysisFileUrl = (workspacePath: string, path: string) =>
  `${API_PREFIX}/files?workspace=${encodeURIComponent(workspacePath)}&path=${encodeURIComponent(path)}`;

const ResultPlotSchema = Schema.Struct({
  fileName: Schema.String,
  path: Schema.String,
  title: Schema.String,
  section: Schema.Literals(RESULT_PLOT_SECTIONS),
});

export class ExportResultsPdf extends Command.Service<ExportResultsPdf>()(
  "fullstack/ExportResultsPdf",
  {
    args: { workspacePath: Schema.String, plots: Schema.Array(ResultPlotSchema) },
    success: AnalysisMessage,
  },
) {
  static readonly layer = this.toLayer(
    Effect.succeed(({ workspacePath, plots }) =>
      Effect.tryPromise({
        try: async (signal) => {
          const { buildResultPdf, RESULT_PDF_FILE_NAME } = await import("./save-result-pdf");
          const sections = [];
          for (const section of visibleResultPlotSections(plots)) {
            const groups = [];
            for (const group of groupResultPlots(
              plots.filter((plot) => plot.section === section),
            )) {
              // Bound concurrent file reads to the plots in one grid.
              // eslint-disable-next-line no-await-in-loop
              const images = await Promise.all(
                group.plots.map(async (plot, index) => {
                  const response = await fetch(analysisFileUrl(workspacePath, plot.path), {
                    signal,
                  });
                  if (!response.ok)
                    throw new Error(`Could not load ${plot.fileName} (${response.status}).`);
                  return {
                    label: group.labels[index] ?? plot.title,
                    bytes: new Uint8Array(await response.arrayBuffer()),
                  };
                }),
              );
              groups.push({
                title: group.title,
                plots: images,
                columns: resultGridColumns(images.length, group.layout),
              });
            }
            sections.push({ title: resultSectionLabel(section), groups });
          }
          const pdf = await buildResultPdf(sections);
          signal.throwIfAborted();
          const url = URL.createObjectURL(
            new Blob([new Uint8Array(pdf)], { type: "application/pdf" }),
          );
          const download = document.createElement("a");
          download.href = url;
          download.download = RESULT_PDF_FILE_NAME;
          document.body.append(download);
          try {
            download.click();
          } finally {
            download.remove();
            setTimeout(() => URL.revokeObjectURL(url), 0);
          }
        },
        catch: (cause) => cause,
      }).pipe(
        Effect.match({
          onFailure: (cause) =>
            AnalysisMessage.ExportPdfFinished({
              notice: cause instanceof Error ? cause.message : "Could not save result PDF.",
            }),
          onSuccess: () => AnalysisMessage.ExportPdfFinished({ notice: "Downloaded results.pdf." }),
        }),
      ),
    ),
  );
}

const ExcludedRoiArgSchema = Schema.Struct({
  sample: Schema.String,
  pos: Schema.Int,
  roi: Schema.Int,
  reason: Schema.optional(Schema.String),
});

export class SaveExcludedRois extends Command.Service<SaveExcludedRois>()(
  "fullstack/SaveExcludedRois",
  {
    args: {
      workspacePath: Schema.String,
      document: Schema.Struct({
        version: Schema.Literal(1),
        excluded: Schema.Array(ExcludedRoiArgSchema),
      }),
    },
    success: AnalysisMessage,
    mode: "queue",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: {
        readonly workspacePath: string;
        readonly document: {
          readonly version: 1;
          readonly excluded: ReadonlyArray<{
            readonly sample: string;
            readonly pos: number;
            readonly roi: number;
            readonly reason?: string | undefined;
          }>;
        };
      }) =>
        api.saveExcludedRois(args.workspacePath, args.document).pipe(
          Effect.map((document) => AnalysisMessage.ExcludedRoisLoaded({ document })),
          Effect.catch((error) =>
            Effect.succeed(AnalysisMessage.ExcludedRoisFailed({ reason: error.reason })),
          ),
        );
    }),
  );
}

export class StartAnalysis extends Command.Service<StartAnalysis>()("fullstack/StartAnalysis", {
  args: { workspacePath: Schema.String, requestId: Schema.String },
  success: AnalysisMessage,
  mode: "queue",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: { readonly workspacePath: string; readonly requestId: string }) =>
        api.startAnalysis(args.workspacePath, args.requestId).pipe(
          Effect.map((progress) => AnalysisMessage.Started({ progress })),
          Effect.catch((error) =>
            Effect.succeed(AnalysisMessage.StartFailed({ reason: error.reason })),
          ),
        );
    }),
  );
}

export class TaskCommand extends Command.Service<TaskCommand>()("fullstack/TaskCommand", {
  args: { command: Schema.String, id: Schema.String },
  success: AnalysisMessage,
  mode: "queue",
}) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args: { readonly command: string; readonly id: string }) => {
        const run =
          args.command === "cancel"
            ? api.cancelTask(args.id)
            : args.command === "dismiss"
              ? api.dismissTask(args.id)
              : args.command === "cancelStep"
                ? api.cancelStep(args.id)
                : api.retryStep(args.id);
        return run.pipe(
          Effect.map((detail) => AnalysisMessage.TaskCommandDone({ detail })),
          Effect.catch((error) =>
            Effect.succeed(AnalysisMessage.TaskCommandFailed({ reason: error.reason })),
          ),
        );
      };
    }),
  );
}

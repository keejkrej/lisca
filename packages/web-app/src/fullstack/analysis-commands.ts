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
import { ReadExcludedRois } from "./analysis-queries";
import { FullstackApi } from "./api";
import { API_PREFIX } from "./routes";
import { ExcludedRoisDocumentSchema } from "./types";

export const analysisFileUrl = (workspacePath: string, path: string, requestId?: string) =>
  `${API_PREFIX}/files?workspace=${encodeURIComponent(workspacePath)}&path=${encodeURIComponent(path)}${requestId ? `&run=${encodeURIComponent(requestId)}` : ""}`;

const ResultPlotSchema = Schema.Struct({
  fileName: Schema.String,
  path: Schema.String,
  title: Schema.String,
  section: Schema.Literals(RESULT_PLOT_SECTIONS),
});

export class ExportResultsPdf extends Command.Service<ExportResultsPdf>()(
  "fullstack/ExportResultsPdf",
  {
    args: {
      workspacePath: Schema.String,
      requestId: Schema.optional(Schema.String),
      plots: Schema.Array(ResultPlotSchema),
    },
    success: AnalysisMessage,
  },
) {
  static readonly layer = this.toLayer(
    Effect.succeed(({ workspacePath, requestId, plots }) =>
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
                  const response = await fetch(
                    analysisFileUrl(workspacePath, plot.path, requestId),
                    {
                      signal,
                      cache: "no-store",
                    },
                  );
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

export class SaveExcludedRois extends Command.Service<SaveExcludedRois>()(
  "fullstack/SaveExcludedRois",
  {
    args: {
      workspacePath: Schema.String,
      document: ExcludedRoisDocumentSchema,
      expected: ExcludedRoisDocumentSchema,
    },
    success: AnalysisMessage,
    mode: "queue",
    invalidates: ({ workspacePath }) => [ReadExcludedRois.entry({ workspacePath })],
    writes: (result) =>
      AnalysisMessage.is("ExcludedRoisLoaded")(result)
        ? [ReadExcludedRois.set({ workspacePath: result.workspacePath }, result.document)]
        : [],
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const api = yield* FullstackApi;
      return (args) =>
        api.saveExcludedRois(args.workspacePath, args.document, args.expected).pipe(
          Effect.map((document) =>
            AnalysisMessage.ExcludedRoisLoaded({ workspacePath: args.workspacePath, document }),
          ),
          Effect.catch((error) =>
            Effect.succeed(AnalysisMessage.ExcludedRoisFailed({ reason: error.reason })),
          ),
        );
    }),
  );
}

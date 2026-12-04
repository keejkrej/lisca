import { createApiClient, toClientEffect } from "../infra/api-client";
import { createAlignerPort, type AlignerPortDeps } from "./aligner";
import { createAnalysisPort } from "./analysis";
import { createAnnotatorPort } from "./annotator";
import type { AppDataPort } from "./types";

export type { AppDataPort, AppHostPort } from "./types";
export type { AnalysisProgress } from "@lisca/contracts";

export type AppPortDeps = AlignerPortDeps;

export function createAppPort(deps: AppPortDeps = {}): AppDataPort {
  const client = createApiClient(deps);
  const aligner = createAlignerPort(deps, client);
  const annotator = createAnnotatorPort(deps, client);
  const analysis = createAnalysisPort(deps, client);

  return {
    ...aligner,
    ...annotator,
    ...analysis,
    saveAssayJson(saveTo, contents) {
      return toClientEffect(client.app.saveAssayJson({ payload: { saveTo, contents } }));
    },
    getAnalysisResults(workspacePath) {
      return toClientEffect(client.app.getAnalysisResults({ query: { workspacePath } }));
    },
    getLatestAnalysisProgress(workspacePath) {
      return toClientEffect(client.app.getLatestAnalysisProgress({ query: { workspacePath } }));
    },
  };
}

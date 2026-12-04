import type { AnalysisProgress, AnalysisStartRequest } from "@lisca/contracts";
import { Atom, AsyncResult as Result } from "effect/reactivity";

import { createAppAnalysisAtoms, invalidateAfter, ReactivityKeys } from "@lisca/client/atoms";
import { appClient } from "../api/app-port";
import { appRuntime } from "./app-query-atoms";

export const appAnalysisAtoms = createAppAnalysisAtoms(appRuntime, appClient);

export const { analysisResultsAtom, analysisCsvAtom } = appAnalysisAtoms;

export const analysisResultsIdleAtom = Atom.make(Result.initial<AnalysisProgress | null>());

export const startAnalysisMutationAtom = appRuntime.fn((input: AnalysisStartRequest) =>
  invalidateAfter(appClient.startAnalysis(input), [
    ReactivityKeys.analysisResults(input.workspacePath),
  ]),
);

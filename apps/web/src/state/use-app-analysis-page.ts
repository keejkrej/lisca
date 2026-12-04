import type { AnalysisProgress, AnalysisCsvFile } from "@lisca/contracts";
import { resultData } from "@lisca/client/atoms";
import type { StateUpdater } from "@lisca/client/atoms/annotator-ui";
import type { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";

import { analysisResultsAtom, analysisResultsIdleAtom } from "../atoms/app-analysis-atoms";
import { shouldAdoptCachedAnalysisProgress, appAnalysisRunActive } from "./app-analysis-run";
import {
  appAnnotateUiActions,
  appAnnotateUiAtom,
  type AppAnnotateStoreState,
} from "./app-annotate-store";
import { appRegistry } from "./app-registry";
import { appWizardAtom } from "./app-store";

export type AppAnalysisPage = {
  readonly workspacePath: string | null;
  readonly analysisResultFiles: AnalysisCsvFile[];
  readonly setAnalysisProgress: (progress: AnalysisProgress | null) => void;
  readonly setAnalysisResultFiles: (files: AnalysisCsvFile[]) => void;
};

export type AppAnalysisPageController = {
  readonly getState: () => AppAnalysisPage;
  readonly subscribe: (listener: () => void) => () => void;
  readonly dispose: () => void;
};

export function createAppAnalysisPageController(
  registry: AtomRegistry.AtomRegistry = appRegistry,
): AppAnalysisPageController {
  let disposed = false;
  let reconciling = false;
  let subscribedAtom: Atom.Atom<AsyncResult.AsyncResult<AnalysisProgress | null, unknown>> | null =
    null;
  let unsubscribeQuery: (() => void) | null = null;
  let currentQueryResult: AsyncResult.AsyncResult<AnalysisProgress | null, unknown> =
    registry.get(analysisResultsIdleAtom);

  const listeners = new Set<() => void>();
  const notify = () => {
    if (disposed) return;
    for (const listener of listeners) listener();
  };

  const setUi = (update: StateUpdater<AppAnnotateStoreState>) => {
    const current = registry.get(appAnnotateUiAtom);
    const next = typeof update === "function" ? update(current) : update;
    if (next !== current) {
      registry.set(appAnnotateUiAtom, next);
    }
  };

  const setAnalysisProgress = (progress: AnalysisProgress | null) =>
    appAnnotateUiActions.setAnalysisProgress(setUi, progress);
  const setAnalysisResultFiles = (files: AnalysisCsvFile[]) =>
    appAnnotateUiActions.setAnalysisResultFiles(setUi, files);

  const resolvedWorkspacePath = (): string | null => {
    const annotateUi = registry.get(appAnnotateUiAtom);
    const wizard = registry.get(appWizardAtom);
    return annotateUi.workspacePath?.trim() || wizard.workspacePath.trim() || null;
  };

  const bindQuerySubscription = () => {
    const annotateUi = registry.get(appAnnotateUiAtom);
    const hasStoredResultFiles = annotateUi.analysisResultFiles.length > 0;
    const path = resolvedWorkspacePath();
    const targetAtom =
      !hasStoredResultFiles && path ? analysisResultsAtom(path) : analysisResultsIdleAtom;
    if (targetAtom === subscribedAtom && unsubscribeQuery) return;
    unsubscribeQuery?.();
    subscribedAtom = targetAtom;
    currentQueryResult = registry.get(targetAtom);
    unsubscribeQuery = registry.subscribe(targetAtom, (next) => {
      currentQueryResult = next;
      reconcile();
    });
  };

  const reconcile = () => {
    if (disposed || reconciling) return;
    reconciling = true;
    try {
      bindQuerySubscription();

      const annotateUi = registry.get(appAnnotateUiAtom);
      const hasStoredResultFiles = annotateUi.analysisResultFiles.length > 0;
      const liveStatus = annotateUi.analysisProgress?.status ?? null;
      if (
        shouldAdoptCachedAnalysisProgress({
          hasStoredResultFiles,
          runActive: appAnalysisRunActive(),
          liveStatus,
        })
      ) {
        const results = resultData(currentQueryResult);
        if (results) {
          setAnalysisProgress(results);
          if (results.resultFiles && results.resultFiles.length > 0) {
            setAnalysisResultFiles(results.resultFiles);
          }
        }
      }
    } finally {
      reconciling = false;
    }
    notify();
  };

  const unsubscribeWizard = registry.subscribe(appWizardAtom, () => reconcile());
  const unsubscribeAnnotate = registry.subscribe(appAnnotateUiAtom, () => reconcile());

  reconcile();

  return {
    getState: () => ({
      workspacePath: resolvedWorkspacePath(),
      analysisResultFiles: registry.get(appAnnotateUiAtom).analysisResultFiles,
      setAnalysisProgress,
      setAnalysisResultFiles,
    }),
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    dispose() {
      disposed = true;
      unsubscribeQuery?.();
      unsubscribeWizard();
      unsubscribeAnnotate();
      listeners.clear();
    },
  };
}

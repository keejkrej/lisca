import type { AnalysisProgress, AnalysisStartRequest, AnalysisCsvFile } from "@lisca/contracts";
import type { StateUpdater } from "@lisca/client/atoms/annotator-ui";
import {
  createAnnotateSessionController,
  type AnnotateState,
} from "@lisca/client/annotate-session/controller";
import { logClientEvent } from "@lisca/client/client-log";
import { runClientEffect } from "@lisca/client/runtime";
import { Effect } from "effect";
import type { AtomRegistry } from "effect/reactivity";

import { appClient, toErrorMessage } from "../api/app-port";
import {
  annotationLabelsAtom,
  labelsIdleAtom,
  roiScanIdleAtom,
  roiWorkspaceScanAtom,
  saveAnnotationLabelsAtom,
  saveRoiFrameAnnotationAtom,
} from "../atoms/app-query-atoms";
import { openAppTaskCenter } from "../components/app-task-center-open";
import {
  claimAppAnalysisRun,
  releaseAppAnalysisRun,
  runAppAnalysis,
  scheduleAppAnalysis,
  appAnalysisRunActive,
} from "./app-analysis-run";
import { navigateAppRoot } from "./app-session-context";
import { setAppAnnotateDirty } from "./app-annotate-guard";
import { nextAppAnnotateRoi, previousAppAnnotateRoi } from "./app-annotate-navigation";
import {
  appAnnotateUiActions,
  appAnnotateUiAtom,
  type AppAnnotateStoreState,
} from "./app-annotate-store";
import { appRegistry } from "./app-registry";
import {
  buildAppAssayJsonFromWizard,
  serializeBasicInfoSnapshot,
  appStoreActions,
  appWizardAtom,
} from "./app-store";

export type AppAnnotateState = AnnotateState & {
  analysisStartConfirm: boolean;
  analysisRequestId: string | null;
  analysisProgress: AnalysisProgress | null;
  analysisResultFiles: AnalysisCsvFile[];
  setAnalysisProgress: (progress: AnalysisProgress | null) => void;
  setAnalysisResultFiles: (files: AnalysisCsvFile[]) => void;
  setAnalysisStartConfirm: (value: boolean) => void;
  startAnalysis: () => void;
  canGoToNextSite: boolean;
  goToNextSite: () => void;
  canGoToPreviousSite: boolean;
  goToPreviousSite: () => void;
  requestContinueToAnalysis: () => void;
  workspaceMissing: boolean;
};

export type AppAnnotateControllerOptions = {
  readonly onNavigate: (to: string) => void;
  readonly registry?: AtomRegistry.AtomRegistry | undefined;
};

export type AppAnnotateController = {
  readonly getState: () => AppAnnotateState;
  readonly subscribe: (listener: () => void) => () => void;
  readonly syncExternal: () => void;
  readonly dispose: () => void;
};

export function createAppAnnotateController(
  options: AppAnnotateControllerOptions,
): AppAnnotateController {
  const registry = options.registry ?? appRegistry;
  let disposed = false;

  const listeners = new Set<() => void>();
  const notify = () => {
    if (disposed) return;
    for (const listener of listeners) listener();
  };

  const getWizard = () => registry.get(appWizardAtom);
  const activeWorkspacePath = (): string | null => getWizard().workspacePath.trim() || null;

  const getUi = (): AppAnnotateStoreState => registry.get(appAnnotateUiAtom);
  const setUi = (update: StateUpdater<AppAnnotateStoreState>) => {
    const current = registry.get(appAnnotateUiAtom);
    const next = typeof update === "function" ? update(current) : update;
    if (next !== current) {
      registry.set(appAnnotateUiAtom, next);
    }
  };

  const syncWorkspaceToUi = () => {
    const path = activeWorkspacePath();
    if (getUi().workspacePath !== path) {
      appAnnotateUiActions.setWorkspacePath(setUi, path);
    }
  };

  syncWorkspaceToUi();

  const runStartAnalysis = (input: AnalysisStartRequest) =>
    Effect.runPromise(appClient.startAnalysis(input));

  const session = createAnnotateSessionController({
    registry,
    annotatorClient: appClient,
    toErrorMessage,
    annotatorUiAtom: appAnnotateUiAtom,
    annotatorUiActions: appAnnotateUiActions,
    roiWorkspaceScanAtom,
    roiScanIdleAtom,
    annotationLabelsAtom,
    labelsIdleAtom,
    saveAnnotationLabelsAtom,
    saveRoiFrameAnnotationAtom,
    workspace: {
      getWorkspacePath: activeWorkspacePath,
      setWorkspacePath: (path) => appAnnotateUiActions.setWorkspacePath(setUi, path),
    },
    guardDirtySelection: (dirty, selectionChanging) => {
      if (!dirty || selectionChanging) return true;
      return window.confirm("Discard unsaved annotation changes?");
    },
  });

  const setAnalysisStartConfirm = (value: boolean) =>
    appAnnotateUiActions.setAnalysisStartConfirm(setUi, value);
  const setAnalysisRequestId = (requestId: string | null) =>
    appAnnotateUiActions.setAnalysisRequestId(setUi, requestId);
  const setAnalysisProgress = (progress: AnalysisProgress | null) =>
    appAnnotateUiActions.setAnalysisProgress(setUi, progress);
  const setAnalysisResultFiles = (files: AnalysisCsvFile[]) =>
    appAnnotateUiActions.setAnalysisResultFiles(setUi, files);
  const setStatus = (status: string | null) => appAnnotateUiActions.setStatus(setUi, status);

  const analysisInFlight = (): boolean => {
    if (appAnalysisRunActive()) return true;
    const progress = getUi().analysisProgress;
    return progress != null && (progress.status === "queued" || progress.status === "running");
  };

  const goToNextSite = () => {
    const current = session.getState();
    const target = nextAppAnnotateRoi(current.scan, current.selection);
    if (!target) return;
    current.changeSelection(() => current.setSelection(target));
  };

  const goToPreviousSite = () => {
    const current = session.getState();
    const target = previousAppAnnotateRoi(current.scan, current.selection);
    if (!target) return;
    current.changeSelection(() => current.setSelection(target));
  };

  const startAnalysis = () => {
    const current = session.getState();
    const workspacePath = current.workspacePath;
    if (!workspacePath || analysisInFlight()) return;
    const token = claimAppAnalysisRun();
    if (token == null) return;
    const wizard = getWizard();
    const assayJson = buildAppAssayJsonFromWizard(wizard);
    const savedSnapshot = serializeBasicInfoSnapshot(wizard);
    const scheduled = scheduleAppAnalysis({
      navigate: () => options.onNavigate("/analysis"),
      start: () => {
        setAnalysisStartConfirm(false);
        openAppTaskCenter("analysis");
        void runAppAnalysis({
          token,
          workspacePath,
          assayJson,
          saveAssayJson: async (path, body) => {
            await runClientEffect(appClient.saveAssayJson(path, body));
          },
          startAnalysis: (input) => runStartAnalysis(input),
          subscribe: (requestId, onProgress) => appClient.onAnalysisProgress(requestId, onProgress),
          setAnalysisProgress,
          setAnalysisRequestId,
          setAnalysisResultFiles,
          setStatus,
          markAssaySaved: () => appStoreActions.setBasicInfoSavedSnapshot(savedSnapshot),
          toErrorMessage,
          onCompleted: () => {
            if (!navigateAppRoot("/analysis")) {
              options.onNavigate("/analysis");
            }
          },
        });
      },
      onNavigateError: (cause) => {
        const message = toErrorMessage(cause, "Could not open Analysis");
        logClientEvent(`analysis navigate failed ${message}`);
        setStatus(message);
      },
    });
    if (!scheduled) releaseAppAnalysisRun(token);
  };

  const requestContinueToAnalysis = () => {
    const current = session.getState();
    if (!current.workspacePath || analysisInFlight()) return;
    if (current.annotation.dirty) {
      const proceed = window.confirm("You have unsaved annotation changes. Analyze anyway?");
      if (!proceed) return;
    }
    startAnalysis();
  };

  const syncDirtyFlag = () => {
    setAppAnnotateDirty(session.getState().annotation.dirty);
  };

  syncDirtyFlag();

  const unsubscribeSession = session.subscribe(() => {
    syncDirtyFlag();
    notify();
  });

  const unsubscribeWizard = registry.subscribe(appWizardAtom, () => {
    syncWorkspaceToUi();
    session.syncExternal();
    syncDirtyFlag();
    notify();
  });

  const unsubscribeUi = registry.subscribe(appAnnotateUiAtom, () => {
    syncDirtyFlag();
    notify();
  });

  const getState = (): AppAnnotateState => {
    const current = session.getState();
    const ui = getUi();
    return {
      ...current,
      analysisStartConfirm: ui.analysisStartConfirm,
      analysisRequestId: ui.analysisRequestId,
      analysisProgress: ui.analysisProgress,
      analysisResultFiles: ui.analysisResultFiles,
      setAnalysisProgress,
      setAnalysisResultFiles,
      setAnalysisStartConfirm,
      startAnalysis,
      canGoToNextSite: nextAppAnnotateRoi(current.scan, current.selection) !== null,
      goToNextSite,
      canGoToPreviousSite: previousAppAnnotateRoi(current.scan, current.selection) !== null,
      goToPreviousSite,
      requestContinueToAnalysis,
      workspaceMissing: !activeWorkspacePath(),
    };
  };

  return {
    getState,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    syncExternal() {
      syncWorkspaceToUi();
      session.syncExternal();
      syncDirtyFlag();
      notify();
    },
    dispose() {
      disposed = true;
      setAppAnnotateDirty(false);
      unsubscribeSession();
      unsubscribeWizard();
      unsubscribeUi();
      session.dispose();
      listeners.clear();
    },
  };
}

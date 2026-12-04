import type {
  AnnotatorUiActions,
  AnnotatorUiAtom,
  AnnotatorUiPersist,
  AnnotatorUiState,
  RoiSelection,
  StateUpdater,
} from "@lisca/client/atoms/annotator-ui";
import {
  createAnnotatorUiActions,
  createDefaultAnnotatorUiState,
  patchAnnotatorUi,
  resetAnnotatorWorkspace,
} from "@lisca/client/atoms/annotator-ui";
import type { AnalysisProgress, AnalysisCsvFile } from "@lisca/contracts";
import { liscaSessionStorage, readStorageJson, writeStorageJson } from "@lisca/utils";
import { Atom } from "effect/reactivity";

import { setAppAtom, appRegistry } from "./app-registry";

export type AppAnnotateSelection = RoiSelection;

export type AppAnalysisState = {
  analysisStartConfirm: boolean;
  analysisRequestId: string | null;
  analysisProgress: AnalysisProgress | null;
  analysisResultFiles: AnalysisCsvFile[];
};

export type AppAnnotateStoreState = AnnotatorUiState & AppAnalysisState;

const defaultAnalysisState = (): AppAnalysisState => ({
  analysisStartConfirm: false,
  analysisRequestId: null,
  analysisProgress: null,
  analysisResultFiles: [],
});

export const APP_ANNOTATE_SESSION_KEY = "lisca-annotate-session";

export type AppAnnotateSessionPersist = Pick<
  AppAnnotateStoreState,
  "workspacePath" | "selection" | "activeLabelId" | "mode" | "tool" | "brushSize" | "overlayOpacity"
>;

export function readAppAnnotateSession(): Partial<AppAnnotateSessionPersist> | null {
  const parsed = readStorageJson<
    Partial<AppAnnotateSessionPersist> & {
      state?: Partial<AppAnnotateSessionPersist>;
    }
  >(liscaSessionStorage(), APP_ANNOTATE_SESSION_KEY);
  if (!parsed) return null;
  return parsed.state ?? parsed;
}

const appAnnotatePersist: AnnotatorUiPersist<AppAnnotateStoreState> = {
  read: () => readAppAnnotateSession(),
  write(state) {
    writeStorageJson(liscaSessionStorage(), APP_ANNOTATE_SESSION_KEY, {
      state: {
        workspacePath: state.workspacePath,
        selection: state.selection,
        activeLabelId: state.activeLabelId,
        mode: state.mode,
        tool: state.tool,
        brushSize: state.brushSize,
        overlayOpacity: state.overlayOpacity,
      } satisfies AppAnnotateSessionPersist,
    });
  },
};

export function createInitialAppAnnotateUiState(): AppAnnotateStoreState {
  return {
    ...createDefaultAnnotatorUiState(),
    ...defaultAnalysisState(),
    ...appAnnotatePersist.read(),
  };
}

export const appAnnotateUiAtom: AnnotatorUiAtom<AppAnnotateStoreState> = Atom.make(
  createInitialAppAnnotateUiState(),
).pipe(Atom.keepAlive);

const annotatorActions = createAnnotatorUiActions(appAnnotatePersist);

export const appAnnotateUiActions: AnnotatorUiActions<AppAnnotateStoreState> & {
  setAnalysisStartConfirm: (
    set: (update: StateUpdater<AppAnnotateStoreState>) => void,
    value: boolean,
  ) => void;
  setAnalysisRequestId: (
    set: (update: StateUpdater<AppAnnotateStoreState>) => void,
    requestId: string | null,
  ) => void;
  setAnalysisProgress: (
    set: (update: StateUpdater<AppAnnotateStoreState>) => void,
    progress: AnalysisProgress | null,
  ) => void;
  setAnalysisResultFiles: (
    set: (update: StateUpdater<AppAnnotateStoreState>) => void,
    files: AnalysisCsvFile[],
  ) => void;
} = {
  ...annotatorActions,
  setWorkspacePath(set, workspacePath) {
    patchAnnotatorUi(set, appAnnotatePersist, (state) => {
      const next = resetAnnotatorWorkspace(state, workspacePath);
      return next === state ? state : { ...next, ...defaultAnalysisState() };
    });
  },
  setAnalysisStartConfirm(set, analysisStartConfirm) {
    patchAnnotatorUi(set, appAnnotatePersist, { analysisStartConfirm });
  },
  setAnalysisRequestId(set, analysisRequestId) {
    patchAnnotatorUi(set, appAnnotatePersist, { analysisRequestId });
  },
  setAnalysisProgress(set, analysisProgress) {
    patchAnnotatorUi(set, appAnnotatePersist, { analysisProgress });
  },
  setAnalysisResultFiles(set, analysisResultFiles) {
    patchAnnotatorUi(set, appAnnotatePersist, { analysisResultFiles });
  },
};

export type AppAnnotateStore = Pick<
  AppAnnotateStoreState,
  "workspacePath" | "analysisProgress" | "analysisResultFiles"
> & {
  readonly setAnalysisProgress: (progress: AnalysisProgress | null) => void;
  readonly setAnalysisResultFiles: (files: AnalysisCsvFile[]) => void;
};

export function getAppAnnotateStore(): AppAnnotateStore {
  const ui = appRegistry.get(appAnnotateUiAtom);
  const setUi = (update: StateUpdater<AppAnnotateStoreState>) =>
    setAppAtom(appAnnotateUiAtom, update);
  return {
    workspacePath: ui.workspacePath,
    analysisProgress: ui.analysisProgress,
    analysisResultFiles: ui.analysisResultFiles,
    setAnalysisProgress: (progress) => appAnnotateUiActions.setAnalysisProgress(setUi, progress),
    setAnalysisResultFiles: (files) => appAnnotateUiActions.setAnalysisResultFiles(setUi, files),
  };
}

import type { AppAssayJson, AppDataSourceKind } from "@lisca/contracts/assay";
import {
  APP_SESSION_KEY,
  basicInfoAssayTitle,
  buildAppAssayJson,
  buildAppAssayJsonFromWizard,
  createInitialAppWizardState,
  isBasicInfoDirty,
  parseAppAssayJson,
  readAppSession,
  serializeBasicInfoSnapshot,
  appWizardActions,
  appWizardAtom,
  type InfoStep,
} from "@lisca/client/atoms/app-ui";

import { setAppAtom, appRegistry } from "./app-registry";

export type {
  AssayId,
  BasicInfoSampleRow,
  InfoStep,
  AppAssayJson,
  AppDataSourceKind,
  AppStep,
  TimelapseUnit,
  IntervalUnit,
} from "@lisca/client/atoms/app-ui";
export {
  ASSAY_CHOICE_LABEL,
  assayDisplayLabel,
  inferDataSourceKind,
} from "@lisca/client/atoms/app-ui";
export {
  APP_SESSION_KEY,
  basicInfoAssayTitle,
  buildAppAssayJson,
  buildAppAssayJsonFromWizard,
  parseAppAssayJson,
  serializeBasicInfoSnapshot,
  isBasicInfoDirty,
  readAppSession,
  createInitialAppWizardState,
  appWizardAtom,
  appWizardActions,
};

export type AppWizardData = ReturnType<typeof createInitialAppWizardState>;

export type AppState = AppWizardData & {
  readonly loadAssayJson: (assayJson: AppAssayJson) => void;
  readonly setAssayId: (id: AppWizardData["assayId"]) => void;
  readonly setInfoStep: (step: InfoStep) => void;
  readonly setDataSourceKind: (kind: AppDataSourceKind) => void;
  readonly patchWizard: (patch: Partial<AppWizardData>) => void;
  readonly setAnalysis: (patch: Partial<NonNullable<AppWizardData["analysis"]>>) => void;
  readonly updateSample: (index: number, patch: Partial<AppWizardData["samples"][number]>) => void;
  readonly addSample: () => void;
  readonly removeSample: (index: number) => void;
  readonly setBasicInfoSavedSnapshot: (snapshot: string | null) => void;
};

const setWizard = (update: AppWizardData | ((current: AppWizardData) => AppWizardData)) =>
  setAppAtom(appWizardAtom, update);

export const appStoreActions = {
  setInfoStep: (infoStep: InfoStep) => appWizardActions.setInfoStep(setWizard, infoStep),
  setDataSourceKind: (dataSourceKind: AppDataSourceKind) =>
    appWizardActions.setDataSourceKind(setWizard, dataSourceKind),
  loadAssayJson: (assayJson: AppAssayJson) => appWizardActions.loadAssayJson(setWizard, assayJson),
  setAssayId: (assayId: AppWizardData["assayId"]) =>
    appWizardActions.setAssayId(setWizard, assayId),
  patchWizard: (patch: Partial<AppWizardData>) => appWizardActions.patchWizard(setWizard, patch),
  setAnalysis: (patch: Partial<NonNullable<AppWizardData["analysis"]>>) =>
    appWizardActions.setAnalysis(setWizard, patch),
  updateSample: (index: number, patch: Partial<AppWizardData["samples"][number]>) =>
    appWizardActions.updateSample(setWizard, index, patch),
  addSample: () => appWizardActions.addSample(setWizard),
  removeSample: (index: number) => appWizardActions.removeSample(setWizard, index),
  setBasicInfoSavedSnapshot: (basicInfoSavedSnapshot: string | null) =>
    appWizardActions.setBasicInfoSavedSnapshot(setWizard, basicInfoSavedSnapshot),
};

export function getAppStore(): AppState {
  return {
    ...appRegistry.get(appWizardAtom),
    ...appStoreActions,
  };
}

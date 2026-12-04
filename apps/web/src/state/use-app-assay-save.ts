import { logClientEvent } from "@lisca/client/client-log";
import {
  appAssayJsonPathForSaveTo,
  touchAppWorkSessionFromAssayPath,
} from "@lisca/client/session/work-session";

import { assayJsonExists, writeAppAssayJson } from "../utils/save-app-assay";
import { recordAppAssayMemory } from "../utils/app-memory";
import { appRegistry } from "./app-registry";
import {
  assayDisplayLabel,
  buildAppAssayJsonFromWizard,
  isBasicInfoDirty,
  serializeBasicInfoSnapshot,
  appStoreActions,
  appWizardAtom,
} from "./app-store";

export type AppAssaySaveOutcome =
  | { readonly kind: "saved" }
  | { readonly kind: "needs_overwrite"; readonly saveTo: string }
  | { readonly kind: "error"; readonly message: string }
  | { readonly kind: "skipped" };

export function isAppAssayDirty(): boolean {
  return isBasicInfoDirty(appRegistry.get(appWizardAtom));
}

export function getAppAssayWorkspacePath(): string {
  return appRegistry.get(appWizardAtom).workspacePath.trim();
}

/**
 * Save the current Metadata wizard state to `<workspace>/assay.json`.
 * Returns a structured outcome so callers can open the overwrite modal or show errors.
 */
export async function saveAppAssay(overwrite: boolean): Promise<AppAssaySaveOutcome> {
  const current = appRegistry.get(appWizardAtom);
  const workspacePath = current.workspacePath.trim();
  if (!workspacePath) {
    return { kind: "error", message: "Pick a workspace folder before saving." };
  }
  if (!current.assayId) {
    return { kind: "skipped" };
  }
  try {
    if (!overwrite && (await assayJsonExists(workspacePath))) {
      return { kind: "needs_overwrite", saveTo: workspacePath };
    }
    const assayJson = buildAppAssayJsonFromWizard(current);
    const label = assayDisplayLabel(assayJson);
    await writeAppAssayJson(workspacePath, assayJson);
    const assayJsonPath = appAssayJsonPathForSaveTo(workspacePath);
    touchAppWorkSessionFromAssayPath(assayJsonPath, label);
    recordAppAssayMemory(assayJsonPath, assayJson);
    appStoreActions.setBasicInfoSavedSnapshot(serializeBasicInfoSnapshot(current));
    logClientEvent(`saved assay ${workspacePath}`);
    return { kind: "saved" };
  } catch (cause) {
    return {
      kind: "error",
      message:
        cause instanceof Error
          ? cause.message
          : "Could not save assay.json. Check the save path and try again.",
    };
  }
}

export type AppAssaySaveState = {
  readonly saving: boolean;
  readonly saveError: string | null;
  readonly saveNotice: string | null;
  readonly overwriteOpen: boolean;
};

export type AppAssaySaveController = {
  readonly dirty: () => boolean;
  readonly workspacePath: () => string;
  readonly getState: () => AppAssaySaveState;
  readonly subscribe: (listener: (state: AppAssaySaveState) => void) => () => void;
  readonly setSaveError: (error: string | null) => void;
  readonly setOverwriteOpen: (open: boolean) => void;
  readonly saveAssay: (overwrite: boolean) => Promise<boolean>;
};

/**
 * Framework-free controller for saving the Metadata wizard to `<workspace>/assay.json`.
 */
export function createAppAssaySaveController(): AppAssaySaveController {
  let state: AppAssaySaveState = {
    saving: false,
    saveError: null,
    saveNotice: null,
    overwriteOpen: false,
  };
  const listeners = new Set<(next: AppAssaySaveState) => void>();

  const update = (patch: Partial<AppAssaySaveState>) => {
    state = { ...state, ...patch };
    for (const listener of listeners) {
      listener(state);
    }
  };

  const saveAssay = async (overwrite: boolean): Promise<boolean> => {
    if (state.saving) return false;
    update({ saving: true, saveError: null, saveNotice: null });
    try {
      const outcome = await saveAppAssay(overwrite);
      switch (outcome.kind) {
        case "saved":
          update({ saveNotice: "Saved assay", overwriteOpen: false });
          return true;
        case "needs_overwrite":
          update({ overwriteOpen: true });
          return false;
        case "error":
          update({ saveError: outcome.message });
          return false;
        case "skipped":
          return false;
      }
    } finally {
      update({ saving: false });
    }
  };

  return {
    dirty: isAppAssayDirty,
    workspacePath: getAppAssayWorkspacePath,
    getState: () => state,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    setSaveError: (saveError) => update({ saveError }),
    setOverwriteOpen: (overwriteOpen) => update({ overwriteOpen }),
    saveAssay,
  };
}

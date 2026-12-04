import { Atom } from "effect/reactivity";

import {
  createAlignUiActions,
  createInitialAlignUiState,
  createAppPersist,
  type AlignUiAtom,
  type AlignUiState,
} from "./align-ui";

export const APP_ALIGN_SESSION_KEY = "lisca-align-session";

const appPersist = createAppPersist(APP_ALIGN_SESSION_KEY);

/** Restores the log-std threshold and zoom lock preferences from the App align session record. */
export function createInitialAppAlignUiState(): AlignUiState {
  const initial = createInitialAlignUiState();
  const session = appPersist.read();
  return {
    ...initial,
    selection: session?.selection ?? initial.selection,
    spacingZoomLocked: session?.spacingZoomLocked ?? initial.spacingZoomLocked,
    patternZoomLocked: session?.patternZoomLocked ?? initial.patternZoomLocked,
    variationExcludeThreshold: session?.variationExcludeThreshold ?? null,
  };
}

export const appAlignUiAtom: AlignUiAtom = Atom.make(createInitialAppAlignUiState()).pipe(
  Atom.keepAlive,
);

export const appAlignUiActions = createAlignUiActions(appPersist, {
  clearSourceOnWorkspaceChange: false,
  preserveSelectionOnScan: true,
  skipRedundantSourceSet: true,
  includeApplySavedAlignState: true,
});

export type AppAlignSessionPersist = Pick<
  AlignUiState,
  | "workspacePath"
  | "source"
  | "selection"
  | "spacingZoomLocked"
  | "patternZoomLocked"
  | "variationExcludeThreshold"
>;

export function readAppAlignSession(): AppAlignSessionPersist | null {
  const session = appPersist.read();
  if (!session) return null;
  return {
    workspacePath: session.workspacePath ?? null,
    source: session.source ?? null,
    selection: session.selection ?? {
      pos: 0,
      channel: 0,
      time: 0,
      z: 0,
    },
    spacingZoomLocked: session.spacingZoomLocked ?? true,
    patternZoomLocked: session.patternZoomLocked ?? true,
    variationExcludeThreshold: session.variationExcludeThreshold ?? null,
  };
}

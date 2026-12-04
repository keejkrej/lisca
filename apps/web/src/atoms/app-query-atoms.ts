import type { AnnotationLabel, RoiWorkspaceScan, WorkspaceScan } from "@lisca/contracts";
import {
  createAppRuntime,
  createAppQueryAtoms,
  invalidateAfter,
  ReactivityKeys,
} from "@lisca/client/atoms";
import { Atom, AsyncResult as Result } from "effect/reactivity";
import { Effect } from "effect";

import { appClient } from "../api/app-port";

export const appRuntime = createAppRuntime();

export const appQueryAtoms = createAppQueryAtoms(appRuntime, appClient);

export const {
  scanSourceAtom,
  roiWorkspaceScanAtom,
  annotationLabelsAtom,
  saveAnnotationLabelsAtom,
  saveRoiFrameAnnotationAtom,
} = appQueryAtoms;

/** Drop cached ROI scan, labels, and analysis results so the app reloads after crops or agent writes. */
export const invalidateRoiWorkspaceAtom = appRuntime.fn((workspacePath: string) =>
  invalidateAfter(Effect.void, [
    ReactivityKeys.roiWorkspace(workspacePath),
    ReactivityKeys.annotationLabels(workspacePath),
    ReactivityKeys.analysisResults(workspacePath),
  ]),
);

export const scanIdleAtom = Atom.make(Result.initial<WorkspaceScan>());
export const roiScanIdleAtom = Atom.make(Result.initial<RoiWorkspaceScan>());
export const labelsIdleAtom = Atom.make(Result.initial<AnnotationLabel[]>());

export { Atom, Result };

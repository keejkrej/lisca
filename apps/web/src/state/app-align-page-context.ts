import type { createAlignCanvasPointerHandlers } from "@lisca/instrument";
import type { VarExcludeController } from "@lisca/smart/var-exclude";

import type { AppAlignState } from "./use-app-align-state";

export type AppAlignPointerHandlers = ReturnType<typeof createAlignCanvasPointerHandlers>;
export type AppVarExclude = VarExcludeController;

export type AppAlignPageContextValue = {
  readonly state: AppAlignState;
  readonly varExclude: AppVarExclude;
  readonly pointer: AppAlignPointerHandlers;
  readonly visibleStatus: string | null;
  readonly excludeActive: () => boolean;
  /** Selection var exclude — additive on current exclusions; applying also excludes edge patterns. */
  readonly requestVarExclude: () => Promise<void>;
  readonly applyExcludePreview: () => void;
  readonly cancelExcludePreview: () => void;
};

export type AppAlignPageController = {
  readonly getContext: () => AppAlignPageContextValue;
  readonly getState: () => AppAlignState;
  readonly setNavigate: (navigate: (to: string) => void) => void;
  readonly subscribe: (listener: () => void) => () => void;
  readonly dispose: () => void;
};

const alignControllers = new Map<string, AppAlignPageController>();

export function registerAppAlignPageController(
  instanceId: string,
  controller: AppAlignPageController,
): AppAlignPageController {
  alignControllers.set(instanceId, controller);
  return controller;
}

export function getAppAlignPageController(instanceId: string): AppAlignPageController | undefined {
  return alignControllers.get(instanceId);
}

export function disposeAppAlignPageController(instanceId: string): void {
  const controller = alignControllers.get(instanceId);
  if (!controller) return;
  alignControllers.delete(instanceId);
  controller.dispose();
}

import type { CropRoiProgress } from "@lisca/contracts";
import { logClientEvent } from "@lisca/client/client-log";
import { clearRoiFrameCache } from "@lisca/client/annotate-session/controller";
import { isDoneCropStatus } from "@lisca/utils";

import { appClient } from "../api/app-port";

type RefreshRoi = (workspacePath: string) => void;

let refreshRoi: RefreshRoi = () => {};
let onCropSettled: (progress: CropRoiProgress, workspacePath: string) => void = () => {};
const cropStops = new Map<string, () => void>();

/** The work-session gate registers this so a finished crop reloads the ROI scan. */
export function bindAppCropRefresh(refresh: RefreshRoi): () => void {
  refreshRoi = refresh;
  return () => {
    if (refreshRoi === refresh) refreshRoi = () => {};
  };
}

/**
 * Align unmounts when Crop opens Annotate, so its progress subscription stops
 * before the task finishes. The settled event clears the running flag that
 * disables Crop on the next visit.
 */
export function bindAppCropSettled(
  listener: (progress: CropRoiProgress, workspacePath: string) => void,
): () => void {
  onCropSettled = listener;
  return () => {
    if (onCropSettled === listener) onCropSettled = () => {};
  };
}

export function refreshAppRoi(workspacePath: string): void {
  clearRoiFrameCache();
  refreshRoi(workspacePath);
}

function isTerminal(status: CropRoiProgress["status"]): boolean {
  return isDoneCropStatus(status);
}

/**
 * Follow a crop after Align unmounts. The align session's own subscription
 * stops on cleanup; this one stays until the task finishes and then reloads ROI.
 */
export function watchAppCrop(requestId: string, workspacePath: string): void {
  const key = `${workspacePath}\0${requestId}`;
  if (cropStops.has(key)) return;
  logClientEvent(`crop started ${requestId}`);
  const stop = appClient.onCropRoiProgress(requestId, (progress) => {
    if (!isTerminal(progress.status)) return;
    const finish = cropStops.get(key);
    cropStops.delete(key);
    finish?.();
    onCropSettled(progress, workspacePath);
    refreshAppRoi(workspacePath);
  });
  cropStops.set(key, stop);
}

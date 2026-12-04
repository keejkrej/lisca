import type { AlignGridPatternCoord } from "@lisca/contracts";

import type { AppAlignState } from "./use-app-align-state";

export function selectAppAlignCanvas(state: AppAlignState) {
  return {
    frame: state.frame,
    grid: state.effectiveGrid,
    toolMode: state.toolMode,
    spacingZoomLocked: state.spacingZoomLocked,
    patternZoomLocked: state.patternZoomLocked,
    manualExclusionEnabled: state.manualExclusionEnabled,
    currentExcludedPatterns: state.currentExcludedPatterns,
    displayedExcludedPatterns: state.displayedExcludedPatterns,
    workspacePath: state.workspacePath,
    frameLoading: state.frameLoading,
    scanLoading: state.scanLoading,
    error: state.error,
    status: state.status,
    commitCanvas: state.commitCanvas,
    setToolMode: state.setToolMode,
    setSpacingZoomLocked: state.setSpacingZoomLocked,
    setPatternZoomLocked: state.setPatternZoomLocked,
    setManualExclusionEnabled: state.setManualExclusionEnabled,
    setExcludedPatternsForCurrentPosition: (patterns: Iterable<AlignGridPatternCoord>) =>
      state.setExcludedPatternsForCurrentPosition(patterns),
  };
}

export type AppAlignCanvasSnapshot = ReturnType<typeof selectAppAlignCanvas>;

export function selectAppAlignCrop(state: AppAlignState) {
  return {
    cropStartConfirm: state.cropStartConfirm,
    cropConfirm: state.cropConfirm,
    cropProgress: state.cropProgress,
    cropping: state.cropping,
    startConfirmedCrop: state.startConfirmedCrop,
    cancelCropStartConfirm: state.cancelCropStartConfirm,
    confirmCropOverwrite: state.confirmCropOverwrite,
    skipExistingCrop: state.skipExistingCrop,
    cancelCropConfirm: state.cancelCropConfirm,
    cancelCrop: state.cancelCrop,
  };
}

export type AppAlignCropSnapshot = ReturnType<typeof selectAppAlignCrop>;

export function selectAppAlignNav(state: AppAlignState) {
  return {
    scan: state.scan,
    frame: state.frame,
    selection: state.selection,
    contrast: state.contrast,
    contrastLocked: state.contrastLocked,
    alignPositions: state.alignPositions,
    canGoBack: state.canGoBack,
    saving: state.saving,
    setSelection: state.setSelection,
    changePosition: state.changePosition,
    setContrast: state.setContrast,
    setContrastLocked: state.setContrastLocked,
    goBack: state.goBack,
    resetCurrent: state.resetCurrent,
  };
}

export type AppAlignNavSnapshot = ReturnType<typeof selectAppAlignNav>;

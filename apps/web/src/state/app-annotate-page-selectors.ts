import type { AppAnnotateState } from "./use-app-annotate-state";

export function selectAppAnnotateNav(state: AppAnnotateState) {
  return {
    scan: state.scan,
    position: state.position,
    selection: state.selection,
    frame: state.frame,
    contrast: state.contrast,
    contrastLocked: state.contrastLocked,
    workspaceMissing: state.workspaceMissing,
    changeSelection: state.changeSelection,
    setSelection: state.setSelection,
    setContrast: state.setContrast,
    setContrastLocked: state.setContrastLocked,
  };
}

export type AppAnnotateNavSnapshot = ReturnType<typeof selectAppAnnotateNav>;

export function selectAppAnnotateCanvas(state: AppAnnotateState) {
  return {
    frame: state.frame,
    labels: state.labels,
    tool: state.tool,
    activeLabelId: state.activeLabelId,
    brushSize: state.brushSize,
    overlayOpacity: state.overlayOpacity,
    annotation: state.annotation,
    canEditSegmentation: state.canEditSegmentation,
    canvasToasts: state.canvasToasts,
  };
}

export type AppAnnotateCanvasSnapshot = ReturnType<typeof selectAppAnnotateCanvas>;

export function selectAppAnnotateDock(state: AppAnnotateState) {
  return {
    mode: state.mode,
    tool: state.tool,
    request: state.request,
    canSave: state.canSave,
    saving: state.saving,
    shortcutsEnabled:
      state.mode === "segmentation" && state.canEditSegmentation && !state.labelDialogOpen,
    scanLoading: state.scanLoading,
    scan: state.scan,
    frameLoading: state.frameLoading,
    workspaceMissing: state.workspaceMissing,
    analysisBusy: Boolean(
      state.analysisProgress &&
      (state.analysisProgress.status === "queued" || state.analysisProgress.status === "running"),
    ),
    setTool: state.setTool,
    handleSave: state.handleSave,
    canGoToNextSite: state.canGoToNextSite,
    goToNextSite: state.goToNextSite,
    canGoToPreviousSite: state.canGoToPreviousSite,
    goToPreviousSite: state.goToPreviousSite,
    requestContinueToAnalysis: state.requestContinueToAnalysis,
  };
}

export type AppAnnotateDockSnapshot = ReturnType<typeof selectAppAnnotateDock>;

export function selectAppAnnotateLabels(state: AppAnnotateState) {
  return {
    labels: state.labels,
    mode: state.mode,
    overlayOpacity: state.overlayOpacity,
    brushSize: state.brushSize,
    activeLabelId: state.activeLabelId,
    annotation: state.annotation,
    canEdit: state.canEdit,
    scanLoading: state.scanLoading,
    frameLoading: state.frameLoading,
    annotationLoading: state.annotationLoading,
    scanError: state.scanError,
    frameError: state.frameError,
    annotationError: state.annotationError,
    saveError: state.saveError,
    workspacePath: state.workspacePath,
    frame: state.frame,
    setMode: state.setMode,
    setOverlayOpacity: state.setOverlayOpacity,
    setBrushSize: state.setBrushSize,
    setActiveLabelId: state.setActiveLabelId,
    openLabelDialog: () => {
      state.setLabelError(null);
      state.setLabelDialogOpen(true);
    },
  };
}

export type AppAnnotateLabelsSnapshot = ReturnType<typeof selectAppAnnotateLabels>;

export function selectAppAnnotateShell(state: AppAnnotateState) {
  return {
    workspacePath: state.workspacePath,
    labelDialogOpen: state.labelDialogOpen,
    labels: state.labels,
    labelError: state.labelError,
    saveLabelsPending: state.saveLabelsPending,
    setLabelDialogOpen: state.setLabelDialogOpen,
    handleSaveLabels: state.handleSaveLabels,
  };
}

export type AppAnnotateShellSnapshot = ReturnType<typeof selectAppAnnotateShell>;

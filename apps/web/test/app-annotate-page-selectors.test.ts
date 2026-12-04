import { describe, expect, it, vi } from "vite-plus/test";

import { selectAppAnnotateDock } from "../src/state/app-annotate-page-selectors";
import type { AppAnnotateState } from "../src/state/use-app-annotate-state";

describe("App annotate page selectors", () => {
  it("derives navigation, shortcuts, and analysis busy state from AppAnnotateState snapshots", () => {
    let mode: "classification" | "segmentation" = "classification";
    let canEditSegmentation = false;
    let labelDialogOpen = false;
    let canGoToNextSite = false;
    let analysisProgress: { status: "queued" | "running" | "completed" } | null = null;
    let goToNextSite = vi.fn();

    const state = {
      get mode() {
        return mode;
      },
      tool: "brush",
      request: null,
      canSave: false,
      saving: false,
      get canEditSegmentation() {
        return canEditSegmentation;
      },
      get labelDialogOpen() {
        return labelDialogOpen;
      },
      scanLoading: false,
      scan: null,
      frameLoading: false,
      workspaceMissing: false,
      get analysisProgress() {
        return analysisProgress;
      },
      get canGoToNextSite() {
        return canGoToNextSite;
      },
      canGoToPreviousSite: false,
      setTool: vi.fn(),
      handleSave: vi.fn(),
      get goToNextSite() {
        return goToNextSite;
      },
      goToPreviousSite: vi.fn(),
      requestContinueToAnalysis: vi.fn(),
    } as unknown as AppAnnotateState;

    const initialDock = selectAppAnnotateDock(state);
    expect(initialDock.shortcutsEnabled).toBe(false);
    expect(initialDock.analysisBusy).toBe(false);
    expect(initialDock.canGoToNextSite).toBe(false);

    mode = "segmentation";
    canEditSegmentation = true;
    analysisProgress = { status: "running" };
    canGoToNextSite = true;
    const runningDock = selectAppAnnotateDock(state);
    expect(runningDock.shortcutsEnabled).toBe(true);
    expect(runningDock.analysisBusy).toBe(true);
    expect(runningDock.canGoToNextSite).toBe(true);

    labelDialogOpen = true;
    expect(selectAppAnnotateDock(state).shortcutsEnabled).toBe(false);
    labelDialogOpen = false;

    analysisProgress = { status: "completed" };
    expect(selectAppAnnotateDock(state).analysisBusy).toBe(false);

    const replacement = vi.fn();
    goToNextSite = replacement;
    selectAppAnnotateDock(state).goToNextSite();
    expect(replacement).toHaveBeenCalledOnce();
  });
});

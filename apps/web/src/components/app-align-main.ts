import type { Html } from "@effect/ui/html";
import { AlignCanvas, CanvasToastStack, type CanvasToastStackOptions } from "@lisca/instrument";
import { StageCanvas, ViewportCard } from "@lisca/ui/shell";
import { formatSelectedAxisValueLabel } from "@lisca/utils";

import type { AppAlignPointerHandlers } from "../state/app-align-page-context";
import {
  selectAppAlignCanvas,
  selectAppAlignCrop,
  selectAppAlignNav,
} from "../state/app-align-page-selectors";
import type { AlignPositionSaveState, AppAlignState } from "../state/use-app-align-state";
import { AppAlignUnsavedChangesModal } from "./app-align-unsaved-changes-modal";
import { AppCropConfirmModal } from "./app-crop-confirm-modal";
import { AppCropStartModal } from "./app-crop-start-modal";
import {
  alignStagePlaceholder,
  AppStagePlaceholderView,
  appStagePlaceholderRoute,
} from "./app-stage-placeholder";

type CanvasStatusMessage = NonNullable<CanvasToastStackOptions["messages"]>[number];

const SAVE_STATE_LABEL: Record<AlignPositionSaveState, string> = {
  saved: "Saved",
  unsaved: "Not saved",
  changed: "Unsaved changes",
};

export type AppAlignMainOptions<M> = {
  readonly state: AppAlignState;
  readonly pointer: AppAlignPointerHandlers;
  readonly visibleStatus: string | null;
  readonly onNavigate: (to: string) => M;
  readonly onResolveUnsavedChanges: (choice: "save" | "discard" | "cancel") => M;
  readonly onCancelCropStart: M;
  readonly onStartConfirmedCrop: M;
  readonly onGoToUnaligned: M;
  readonly onCancelCropConfirm: M;
  readonly onSkipExistingCrop: M;
  readonly onConfirmCropOverwrite: M;
};

export function AppAlignMain<M>(h: Html.H<M>, options: AppAlignMainOptions<M>) {
  const { state, pointer } = options;
  const canvas = selectAppAlignCanvas(state);
  const nav = selectAppAlignNav(state);
  const crop = selectAppAlignCrop(state);

  const activeToastStatus = canvas.frameLoading
    ? "Loading frame"
    : canvas.scanLoading
      ? "Scanning source"
      : options.visibleStatus;

  const toasts: CanvasStatusMessage[] = canvas.error
    ? [{ text: canvas.error, tone: "error" }]
    : activeToastStatus
      ? [{ text: activeToastStatus }]
      : [];

  const placeholder = alignStagePlaceholder({
    workspacePath: state.workspacePath,
    hasSource: state.source != null,
    scanLoading: state.scanLoading,
    hasScan: state.scan != null,
    alignPositionCount: state.alignPositions.length,
    error: state.error,
  });

  const formattedLabel = formatSelectedAxisValueLabel(
    nav.alignPositions,
    nav.selection.pos,
    nav.scan?.positionLabels,
  );
  const positionLabel = formattedLabel || String(nav.selection.pos).padStart(2, "0");

  const stage = placeholder
    ? AppStagePlaceholderView(h, {
        title: placeholder.title,
        description: placeholder.description,
        actionLabel: placeholder.actionLabel,
        ...(placeholder.action !== undefined
          ? { onAction: options.onNavigate(appStagePlaceholderRoute(placeholder.action)) }
          : {}),
      })
    : ViewportCard(h, {
        children: StageCanvas(h, {
          notice: CanvasToastStack(h, { messages: toasts }),
          captionLeft: `Position ${positionLabel} · ${SAVE_STATE_LABEL[state.positionSaveState]}`,
          captionRight: canvas.frame
            ? `${canvas.frame.width} × ${canvas.frame.height} px`
            : "No frame",
          children: AlignCanvas(h, {
            class: "h-full w-full",
            cursor: pointer.cursor(),
            excludedPatterns: canvas.displayedExcludedPatterns,
            frame: canvas.frame,
            grid: canvas.grid,
            toolMode: canvas.toolMode,
            previewGridRef: pointer.previewGridRef,
            previewRedrawRef: pointer.previewRedrawRef,
            onVirtualPointerCancel: pointer.handlePointerCancel,
            onVirtualPointerDown: pointer.handlePointerDown,
            onVirtualPointerMove: pointer.handlePointerMove,
            onVirtualPointerUp: pointer.handlePointerEnd,
          }),
        }),
      });

  return [
    stage,
    AppAlignUnsavedChangesModal(h, {
      open: state.unsavedChangesPrompt,
      pos: state.selection.pos,
      error: state.error,
      saving: state.saving,
      onResolve: options.onResolveUnsavedChanges,
    }),
    AppCropStartModal(h, {
      confirm: crop.cropStartConfirm,
      scan: state.scan,
      onCancel: options.onCancelCropStart,
      onStart: options.onStartConfirmedCrop,
      onGoToUnaligned: options.onGoToUnaligned,
    }),
    AppCropConfirmModal(h, {
      confirm: crop.cropConfirm,
      onCancel: options.onCancelCropConfirm,
      onSkipExisting: options.onSkipExistingCrop,
      onOverwrite: options.onConfirmCropOverwrite,
    }),
  ];
}

import { Subscription, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import type { AnnotationLabel, ContrastWindow } from "@lisca/contracts";
import {
  LabelCreationDialog,
  type AnnotationControlValue,
  type AnnotationMode,
  type AnnotationTool,
  type RoiFrameSelection,
} from "@lisca/instrument";
import { AppShell } from "@lisca/ui/shell";
import { Effect, Queue, Schema, Stream } from "effect";

import { appExpertModeAtom } from "../atoms/app-expert-atoms";
import { AppAnnotateInstrumentStack } from "../components/app-annotate-instrument-stack";
import { AppAnnotateMain } from "../components/app-annotate-main";
import { AppLeft } from "../components/app-left";
import { AppRightPanel } from "../components/app-right-panel";
import { AppTopBar } from "../components/app-top-bar";
import { AppNavigationMessage, AppNavigationProvider } from "../navigation/app-router";
import { appCommandShortcutSubscription } from "../navigation/use-app-command-shortcut";
import {
  disposeAppAnnotatePageController,
  getOrCreateAppAnnotatePageController,
  nextAppAnnotateInstanceId,
} from "../state/app-annotate-page-context";
import {
  selectAppAnnotateDock,
  selectAppAnnotateShell,
} from "../state/app-annotate-page-selectors";
import { appAtomsSubscription, appRegistry } from "../state/app-registry";

const AnnotatePageMessage = UiSchema.TaggedEnum({
  Updated: {},
  Navigate: { to: Schema.String },
  ChangeSelection: { patch: Schema.Any },
  SetContrast: { contrast: Schema.Any, lock: Schema.Boolean },
  SetContrastLocked: { locked: Schema.Boolean },
  SetMode: { mode: Schema.Any },
  SetTool: { tool: Schema.Any },
  SetOverlayOpacity: { value: Schema.Number },
  SetBrushSize: { value: Schema.Number },
  SetActiveLabelId: { id: Schema.String },
  OpenLabelDialog: {},
  SetLabelDialogOpen: { open: Schema.Boolean },
  SaveLabels: { labels: Schema.Any },
  Undo: {},
  Redo: {},
  Discard: {},
  CommitAnnotation: { value: Schema.Any },
  MaskCommit: { mask: Schema.Any },
  SmartSegmentClick: { x: Schema.Number, y: Schema.Number, negative: Schema.Boolean },
  SmartEraseClick: { x: Schema.Number, y: Schema.Number },
  Save: {},
  GoBack: {},
  GoNext: {},
  Analyze: {},
});

export const AnnotatePage = Html.component({
  name: "AnnotatePage",
  props: Schema.Struct({}),
  model: Schema.Struct({
    instanceId: Schema.String,
    version: Schema.Number,
  }),
  message: AnnotatePageMessage,
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({
    instanceId: nextAppAnnotateInstanceId(),
    version: 0,
  }),
  update: {
    Updated: ($) => $.evolve({ version: (v) => v + 1 }),
    Navigate: ($, { to }) => $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to })),
    ChangeSelection: ($, { patch }) => {
      const state = getOrCreateAppAnnotatePageController($.model.instanceId).getState();
      state.changeSelection(() => state.setSelection(patch as Partial<RoiFrameSelection>));
      return $.evolve({ version: (v) => v + 1 });
    },
    SetContrast: ($, { contrast, lock }) => {
      const state = getOrCreateAppAnnotatePageController($.model.instanceId).getState();
      if (lock) state.setContrastLocked(true);
      state.setContrast(contrast as ContrastWindow | null);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetContrastLocked: ($, { locked }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().setContrastLocked(locked);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetMode: ($, { mode }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId)
        .getState()
        .setMode(mode as AnnotationMode);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetTool: ($, { tool }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId)
        .getState()
        .setTool(tool as AnnotationTool);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetOverlayOpacity: ($, { value }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().setOverlayOpacity(value);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetBrushSize: ($, { value }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().setBrushSize(value);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetActiveLabelId: ($, { id }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().setActiveLabelId(id);
      return $.evolve({ version: (v) => v + 1 });
    },
    OpenLabelDialog: ($) => {
      const state = getOrCreateAppAnnotatePageController($.model.instanceId).getState();
      state.setLabelError(null);
      state.setLabelDialogOpen(true);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetLabelDialogOpen: ($, { open }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().setLabelDialogOpen(open);
      return $.evolve({ version: (v) => v + 1 });
    },
    SaveLabels: ($, { labels }) => {
      void getOrCreateAppAnnotatePageController($.model.instanceId)
        .getState()
        .handleSaveLabels(labels as AnnotationLabel[]);
      return $.evolve({ version: (v) => v + 1 });
    },
    Undo: ($) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().annotation.undo();
      return $.evolve({ version: (v) => v + 1 });
    },
    Redo: ($) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().annotation.redo();
      return $.evolve({ version: (v) => v + 1 });
    },
    Discard: ($) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().annotation.discard();
      return $.evolve({ version: (v) => v + 1 });
    },
    CommitAnnotation: ($, { value }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId)
        .getState()
        .annotation.commit(value as AnnotationControlValue);
      return $.evolve({ version: (v) => v + 1 });
    },
    MaskCommit: ($, { mask }) => {
      getOrCreateAppAnnotatePageController($.model.instanceId)
        .getContext()
        .onMaskCommit(mask as Uint8Array);
      return $.evolve({ version: (v) => v + 1 });
    },
    SmartSegmentClick: ($, { x, y, negative }) => {
      void getOrCreateAppAnnotatePageController($.model.instanceId)
        .getContext()
        .smartSegment.handleClick({ x, y, negative });
      return $.evolve({ version: (v) => v + 1 });
    },
    SmartEraseClick: ($, { x, y }) => {
      void getOrCreateAppAnnotatePageController($.model.instanceId)
        .getContext()
        .smartSegment.handleEraseClick({ x, y });
      return $.evolve({ version: (v) => v + 1 });
    },
    Save: ($) => {
      void getOrCreateAppAnnotatePageController($.model.instanceId).getState().handleSave();
      return $.evolve({ version: (v) => v + 1 });
    },
    GoBack: ($) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().goToPreviousSite();
      return $.evolve({ version: (v) => v + 1 });
    },
    GoNext: ($) => {
      getOrCreateAppAnnotatePageController($.model.instanceId).getState().goToNextSite();
      return $.evolve({ version: (v) => v + 1 });
    },
    Analyze: ($) => {
      getOrCreateAppAnnotatePageController($.model.instanceId)
        .getState()
        .requestContinueToAnalysis();
      return $.evolve({ version: (v) => v + 1 });
    },
  },
  subscriptions: ({ model }) => {
    const controller = getOrCreateAppAnnotatePageController(model.instanceId);
    const state = controller.getState();
    const dock = selectAppAnnotateDock(state);
    const disableContinue =
      dock.frameLoading || !dock.request || dock.analysisBusy || dock.workspaceMissing;

    return [
      Subscription.make("app-annotate-controller", model.instanceId, (instanceId) =>
        Stream.callback<typeof AnnotatePageMessage.Type>((queue) => {
          const active = getOrCreateAppAnnotatePageController(instanceId);
          active.setNavigate((to) => {
            Queue.offerUnsafe(queue, AnnotatePageMessage.Navigate({ to }));
          });
          const unsubscribe = active.subscribe(() => {
            Queue.offerUnsafe(queue, AnnotatePageMessage.Updated());
          });
          Queue.offerUnsafe(queue, AnnotatePageMessage.Updated());
          return Effect.addFinalizer(() =>
            Effect.sync(() => {
              unsubscribe();
              disposeAppAnnotatePageController(instanceId);
            }),
          );
        }),
      ),
      appAtomsSubscription<typeof AnnotatePageMessage.Type>(
        "app-annotate-expert",
        [appExpertModeAtom],
        AnnotatePageMessage.Updated(),
      ),
      appCommandShortcutSubscription<typeof AnnotatePageMessage.Type>(
        "save",
        dock.canSave && !dock.saving,
        AnnotatePageMessage.Save(),
      ),
      appCommandShortcutSubscription<typeof AnnotatePageMessage.Type>(
        "back",
        dock.canGoToPreviousSite,
        AnnotatePageMessage.GoBack(),
      ),
      appCommandShortcutSubscription<typeof AnnotatePageMessage.Type>(
        "next",
        dock.canGoToNextSite,
        AnnotatePageMessage.GoNext(),
      ),
      appCommandShortcutSubscription<typeof AnnotatePageMessage.Type>(
        "analyze",
        !disableContinue,
        AnnotatePageMessage.Analyze(),
      ),
    ];
  },
  view: (h, model) => {
    const controller = getOrCreateAppAnnotatePageController(model.instanceId);
    const ctx = controller.getContext();
    const { state } = ctx;
    const shell = selectAppAnnotateShell(state);
    const expertMode = appRegistry.get(appExpertModeAtom);

    return AppShell(h, {
      key: "annotate-shell",
      leftWidthClass: "w-rail",
      left: AppLeft(h, { key: "app-left" }),
      topBar: AppTopBar(h, { key: "app-top-bar", showExpert: true }),
      main: [
        AppAnnotateMain(h, {
          state,
          smartSegmentState: ctx.smartSegmentState,
          smartSegmentStatus: ctx.smartSegmentStatus,
          smartSegmentError: ctx.smartSegmentError,
          onNavigate: (to) => AnnotatePageMessage.Navigate({ to }),
          onMaskCommit: (mask) => AnnotatePageMessage.MaskCommit({ mask }),
          onSmartSegmentClick: (click) => AnnotatePageMessage.SmartSegmentClick(click),
          onSmartEraseClick: (click) => AnnotatePageMessage.SmartEraseClick(click),
        }),
        LabelCreationDialog(h, {
          key: "annotate-label-dialog",
          error: shell.labelError,
          labels: shell.labels,
          open: shell.labelDialogOpen,
          saving: shell.saveLabelsPending,
          workspacePath: shell.workspacePath,
          onOpenChange: (open) => AnnotatePageMessage.SetLabelDialogOpen({ open }),
          onSave: (labels) => AnnotatePageMessage.SaveLabels({ labels }),
        }),
      ],
      rightWidthClass: "w-rail",
      right: AppRightPanel(h, {
        key: "app-right-panel",
        expertMode,
        children: AppAnnotateInstrumentStack(h, {
          state,
          expertMode,
          onSelectionChange: (patch) => AnnotatePageMessage.ChangeSelection({ patch }),
          onContrastChange: (contrast, meta) =>
            AnnotatePageMessage.SetContrast({ contrast, lock: Boolean(meta?.lock) }),
          onContrastLockedChange: (locked) => AnnotatePageMessage.SetContrastLocked({ locked }),
          onModeChange: (mode) => AnnotatePageMessage.SetMode({ mode }),
          onToolChange: (tool) => AnnotatePageMessage.SetTool({ tool }),
          onOverlayOpacityChange: (value) => AnnotatePageMessage.SetOverlayOpacity({ value }),
          onBrushSizeChange: (value) => AnnotatePageMessage.SetBrushSize({ value }),
          onActiveLabelIdChange: (id) => AnnotatePageMessage.SetActiveLabelId({ id }),
          onOpenLabelDialog: AnnotatePageMessage.OpenLabelDialog(),
          onUndo: AnnotatePageMessage.Undo(),
          onRedo: AnnotatePageMessage.Redo(),
          onDiscard: AnnotatePageMessage.Discard(),
          onCommitAnnotation: (value) => AnnotatePageMessage.CommitAnnotation({ value }),
          onSave: AnnotatePageMessage.Save(),
          onBack: AnnotatePageMessage.GoBack(),
          onNext: AnnotatePageMessage.GoNext(),
          onAnalyze: AnnotatePageMessage.Analyze(),
        }),
      }),
    });
  },
});

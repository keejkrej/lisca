import { Subscription, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import type {
  AlignGridPatternCoord,
  AlignGridShape,
  AlignGridState,
  ContrastWindow,
  FrameRequest,
} from "@lisca/contracts";
import { appAlignPositionNav } from "@lisca/client/app/source";
import { AppShell } from "@lisca/ui/shell";
import type { AlignGridToolMode } from "@lisca/utils";
import { Effect, Queue, Schema, Stream } from "effect";

import { appExpertModeAtom } from "../atoms/app-expert-atoms";
import { AppAlignInstrumentStack } from "../components/app-align-instrument-stack";
import { AppAlignMain } from "../components/app-align-main";
import { AppAlignVariationExcludeDialog } from "../components/app-align-variation-exclude-dialog";
import { AppLeft } from "../components/app-left";
import { AppRightPanel } from "../components/app-right-panel";
import { AppTopBar } from "../components/app-top-bar";
import { AppNavigationMessage, AppNavigationProvider } from "../navigation/app-router";
import { appCommandShortcutSubscription } from "../navigation/use-app-command-shortcut";
import {
  disposeAppAlignPageController,
  getOrCreateAppAlignPageController,
  nextAppAlignInstanceId,
} from "../state/app-align-page-provider";
import { appAtomsSubscription, appRegistry } from "../state/app-registry";

const AlignPageMessage = UiSchema.TaggedEnum({
  Updated: {},
  Navigate: { to: Schema.String },
  ChangePosition: { pos: Schema.Number },
  SetSelection: { patch: Schema.Any },
  SetContrast: { contrast: Schema.Any, lock: Schema.Boolean },
  SetContrastLocked: { locked: Schema.Boolean },
  DetectGrid: { shape: Schema.optional(Schema.Any) },
  SetGrid: { grid: Schema.Any },
  AdjustTranslation: { dx: Schema.Number, dy: Schema.Number },
  ClearDrift: {},
  ClearKeyframe: {},
  SetDriftDelta: { dx: Schema.Number, dy: Schema.Number },
  SetKeyframe: {},
  SetReference: {},
  SetToolMode: { mode: Schema.Any },
  SetSpacingZoomLocked: { locked: Schema.Boolean },
  SetPatternZoomLocked: { locked: Schema.Boolean },
  SetManualExclusionEnabled: { enabled: Schema.Boolean },
  SetExcludedPatterns: { patterns: Schema.Any },
  RequestVarExclude: {},
  ApplyVarExclude: {},
  CancelVarExclude: {},
  SetVarExcludeThreshold: { threshold: Schema.Number },
  Save: {},
  GoBack: {},
  GoNext: {},
  RequestCrop: {},
  ResolveUnsavedChanges: { choice: Schema.Literals(["save", "discard", "cancel"]) },
  CancelCropStart: {},
  StartConfirmedCrop: {},
  GoToUnaligned: {},
  CancelCropConfirm: {},
  SkipExistingCrop: {},
  ConfirmCropOverwrite: {},
});

export const AlignPage = Html.component({
  name: "AlignPage",
  props: Schema.Struct({}),
  model: Schema.Struct({
    instanceId: Schema.String,
    version: Schema.Number,
  }),
  message: AlignPageMessage,
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({
    instanceId: nextAppAlignInstanceId(),
    version: 0,
  }),
  update: {
    Updated: ($) => $.evolve({ version: (v) => v + 1 }),
    Navigate: ($, { to }) => $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to })),
    ChangePosition: ($, { pos }) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().changePosition(pos);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetSelection: ($, { patch }) => {
      getOrCreateAppAlignPageController($.model.instanceId)
        .getState()
        .setSelection(patch as Partial<FrameRequest>);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetContrast: ($, { contrast, lock }) => {
      const state = getOrCreateAppAlignPageController($.model.instanceId).getState();
      if (lock) state.setContrastLocked(true);
      state.setContrast(contrast as ContrastWindow | null);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetContrastLocked: ($, { locked }) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().setContrastLocked(locked);
      return $.evolve({ version: (v) => v + 1 });
    },
    DetectGrid: ($, { shape }) => {
      void getOrCreateAppAlignPageController($.model.instanceId)
        .getState()
        .detectGrid(shape as AlignGridShape | undefined);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetGrid: ($, { grid }) => {
      getOrCreateAppAlignPageController($.model.instanceId)
        .getState()
        .setGrid(grid as AlignGridState);
      return $.evolve({ version: (v) => v + 1 });
    },
    AdjustTranslation: ($, { dx, dy }) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().adjustTranslation(dx, dy);
      return $.evolve({ version: (v) => v + 1 });
    },
    ClearDrift: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().clearDrift();
      return $.evolve({ version: (v) => v + 1 });
    },
    ClearKeyframe: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().clearKeyframe();
      return $.evolve({ version: (v) => v + 1 });
    },
    SetDriftDelta: ($, { dx, dy }) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().setDriftDelta(dx, dy);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetKeyframe: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().setKeyframe();
      return $.evolve({ version: (v) => v + 1 });
    },
    SetReference: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().setReference();
      return $.evolve({ version: (v) => v + 1 });
    },
    SetToolMode: ($, { mode }) => {
      getOrCreateAppAlignPageController($.model.instanceId)
        .getState()
        .setToolMode(mode as AlignGridToolMode);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetSpacingZoomLocked: ($, { locked }) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().setSpacingZoomLocked(locked);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetPatternZoomLocked: ($, { locked }) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().setPatternZoomLocked(locked);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetManualExclusionEnabled: ($, { enabled }) => {
      getOrCreateAppAlignPageController($.model.instanceId)
        .getState()
        .setManualExclusionEnabled(enabled);
      return $.evolve({ version: (v) => v + 1 });
    },
    SetExcludedPatterns: ($, { patterns }) => {
      getOrCreateAppAlignPageController($.model.instanceId)
        .getState()
        .setExcludedPatternsForCurrentPosition(patterns as AlignGridPatternCoord[]);
      return $.evolve({ version: (v) => v + 1 });
    },
    RequestVarExclude: ($) => {
      void getOrCreateAppAlignPageController($.model.instanceId).getContext().requestVarExclude();
      return $.evolve({ version: (v) => v + 1 });
    },
    ApplyVarExclude: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getContext().applyExcludePreview();
      return $.evolve({ version: (v) => v + 1 });
    },
    CancelVarExclude: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getContext().cancelExcludePreview();
      return $.evolve({ version: (v) => v + 1 });
    },
    SetVarExcludeThreshold: ($, { threshold }) => {
      getOrCreateAppAlignPageController($.model.instanceId)
        .getState()
        .setVariationExcludeThreshold(threshold);
      return $.evolve({ version: (v) => v + 1 });
    },
    Save: ($) => {
      void getOrCreateAppAlignPageController($.model.instanceId).getState().saveCurrentPosition();
      return $.evolve({ version: (v) => v + 1 });
    },
    GoBack: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().goBack();
      return $.evolve({ version: (v) => v + 1 });
    },
    GoNext: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().goNext();
      return $.evolve({ version: (v) => v + 1 });
    },
    RequestCrop: ($) => {
      void getOrCreateAppAlignPageController($.model.instanceId).getState().requestCrop();
      return $.evolve({ version: (v) => v + 1 });
    },
    ResolveUnsavedChanges: ($, { choice }) => {
      void getOrCreateAppAlignPageController($.model.instanceId)
        .getState()
        .resolveUnsavedChanges(choice);
      return $.evolve({ version: (v) => v + 1 });
    },
    CancelCropStart: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().cancelCropStartConfirm();
      return $.evolve({ version: (v) => v + 1 });
    },
    StartConfirmedCrop: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().startConfirmedCrop();
      return $.evolve({ version: (v) => v + 1 });
    },
    GoToUnaligned: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().goToUnalignedPosition();
      return $.evolve({ version: (v) => v + 1 });
    },
    CancelCropConfirm: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().cancelCropConfirm();
      return $.evolve({ version: (v) => v + 1 });
    },
    SkipExistingCrop: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().skipExistingCrop();
      return $.evolve({ version: (v) => v + 1 });
    },
    ConfirmCropOverwrite: ($) => {
      getOrCreateAppAlignPageController($.model.instanceId).getState().confirmCropOverwrite();
      return $.evolve({ version: (v) => v + 1 });
    },
  },
  subscriptions: ({ model }) => {
    const controller = getOrCreateAppAlignPageController(model.instanceId);
    const state = controller.getState();
    const busy = state.saving || state.preparingCrop || state.cropping;
    const frameReady = Boolean(state.frame);
    const positionNav = appAlignPositionNav(state.alignPositions, state.selection.pos);

    return [
      Subscription.make("app-align-controller", model.instanceId, (instanceId) =>
        Stream.callback<typeof AlignPageMessage.Type>((queue) => {
          const active = getOrCreateAppAlignPageController(instanceId);
          active.setNavigate((to) => {
            Queue.offerUnsafe(queue, AlignPageMessage.Navigate({ to }));
          });
          const unsubscribe = active.subscribe(() => {
            Queue.offerUnsafe(queue, AlignPageMessage.Updated());
          });
          Queue.offerUnsafe(queue, AlignPageMessage.Updated());
          return Effect.addFinalizer(() =>
            Effect.sync(() => {
              unsubscribe();
              disposeAppAlignPageController(instanceId);
            }),
          );
        }),
      ),
      appAtomsSubscription<typeof AlignPageMessage.Type>(
        "app-align-expert",
        [appExpertModeAtom],
        AlignPageMessage.Updated(),
      ),
      appCommandShortcutSubscription<typeof AlignPageMessage.Type>(
        "save",
        !busy && frameReady,
        AlignPageMessage.Save(),
      ),
      appCommandShortcutSubscription<typeof AlignPageMessage.Type>(
        "back",
        !busy && positionNav.canGoBack,
        AlignPageMessage.GoBack(),
      ),
      appCommandShortcutSubscription<typeof AlignPageMessage.Type>(
        "next",
        !busy && positionNav.canGoNext,
        AlignPageMessage.GoNext(),
      ),
      appCommandShortcutSubscription<typeof AlignPageMessage.Type>(
        "crop",
        !busy && frameReady,
        AlignPageMessage.RequestCrop(),
      ),
    ];
  },
  view: (h, model) => {
    const controller = getOrCreateAppAlignPageController(model.instanceId);
    const ctx = controller.getContext();
    const { state } = ctx;
    const expertMode = appRegistry.get(appExpertModeAtom);

    const stackProps = {
      state,
      varExcludeActive: ctx.excludeActive(),
      onChangePosition: (pos: number) => AlignPageMessage.ChangePosition({ pos }),
      onSelectionChange: (patch: Partial<FrameRequest>) => AlignPageMessage.SetSelection({ patch }),
      onContrastChange: (contrast: ContrastWindow | null, meta?: { readonly lock?: boolean }) =>
        AlignPageMessage.SetContrast({ contrast, lock: Boolean(meta?.lock) }),
      onContrastLockedChange: (locked: boolean) => AlignPageMessage.SetContrastLocked({ locked }),
      onDetectGrid: (shape?: AlignGridShape) =>
        AlignPageMessage.DetectGrid(shape !== undefined ? { shape } : {}),
      onGridChange: (grid: AlignGridState) => AlignPageMessage.SetGrid({ grid }),
      onTranslationDelta: (dx: number, dy: number) =>
        AlignPageMessage.AdjustTranslation({ dx, dy }),
      onClearDrift: AlignPageMessage.ClearDrift(),
      onClearKeyframe: AlignPageMessage.ClearKeyframe(),
      onDeltaChange: (dx: number, dy: number) => AlignPageMessage.SetDriftDelta({ dx, dy }),
      onSetKeyframe: AlignPageMessage.SetKeyframe(),
      onSetReference: AlignPageMessage.SetReference(),
      onToolModeChange: (mode: AlignGridToolMode) => AlignPageMessage.SetToolMode({ mode }),
      onSpacingZoomLockedChange: (locked: boolean) =>
        AlignPageMessage.SetSpacingZoomLocked({ locked }),
      onPatternZoomLockedChange: (locked: boolean) =>
        AlignPageMessage.SetPatternZoomLocked({ locked }),
      onManualExclusionEnabledChange: (enabled: boolean) =>
        AlignPageMessage.SetManualExclusionEnabled({ enabled }),
      onExcludedPatternsChange: (patterns: AlignGridPatternCoord[]) =>
        AlignPageMessage.SetExcludedPatterns({ patterns }),
      onVariationExclude: AlignPageMessage.RequestVarExclude(),
      onApplyVariationExclude: AlignPageMessage.ApplyVarExclude(),
      onCancelVariationExclude: AlignPageMessage.CancelVarExclude(),
      onVariationExcludeThresholdChange: (threshold: number) =>
        AlignPageMessage.SetVarExcludeThreshold({ threshold }),
      onSave: AlignPageMessage.Save(),
      onBack: AlignPageMessage.GoBack(),
      onNext: AlignPageMessage.GoNext(),
      onCrop: AlignPageMessage.RequestCrop(),
    };

    return AppShell(h, {
      key: "align-shell",
      leftWidthClass: "w-rail",
      left: AppLeft(h, { key: "app-left" }),
      topBar: AppTopBar(h, { key: "app-top-bar", showExpert: true }),
      main: [
        ...AppAlignMain(h, {
          state,
          pointer: ctx.pointer,
          visibleStatus: ctx.visibleStatus,
          onNavigate: (to) => AlignPageMessage.Navigate({ to }),
          onResolveUnsavedChanges: (choice) => AlignPageMessage.ResolveUnsavedChanges({ choice }),
          onCancelCropStart: AlignPageMessage.CancelCropStart(),
          onStartConfirmedCrop: AlignPageMessage.StartConfirmedCrop(),
          onGoToUnaligned: AlignPageMessage.GoToUnaligned(),
          onCancelCropConfirm: AlignPageMessage.CancelCropConfirm(),
          onSkipExistingCrop: AlignPageMessage.SkipExistingCrop(),
          onConfirmCropOverwrite: AlignPageMessage.ConfirmCropOverwrite(),
        }),
        AppAlignVariationExcludeDialog(h, {
          state: state.variationExcludePreview,
          onApply: AlignPageMessage.ApplyVarExclude(),
          onCancel: AlignPageMessage.CancelVarExclude(),
          onThresholdChange: (threshold) => AlignPageMessage.SetVarExcludeThreshold({ threshold }),
        }),
      ],
      rightWidthClass: "w-rail",
      right: AppRightPanel(h, {
        key: "app-right-panel",
        expertMode,
        children: AppAlignInstrumentStack(h, stackProps),
        expert: AppAlignInstrumentStack(h, { ...stackProps, expert: true }),
      }),
    });
  },
});

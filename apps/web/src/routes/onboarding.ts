import { UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { PanelSection, RailControlStack } from "@lisca/ui/patterns";
import { Button } from "@lisca/ui/primitives";
import { AppShell } from "@lisca/ui/shell";
import { Schema } from "effect";

import { AppLeft } from "../components/app-left";
import { AppOnboardingGuideStep } from "../components/app-onboarding-view";
import { AppRightPanel } from "../components/app-right-panel";
import { AppTopBar } from "../components/app-top-bar";
import { AppNavigationMessage, AppNavigationProvider } from "../navigation/app-router";
import { appRegistry } from "../state/app-registry";
import { isBasicInfoDirty, appStoreActions, appWizardAtom } from "../state/app-store";

const AssayIdSchema = Schema.Literals([
  "transfection",
  "killing-death-reporter",
  "killing-engagement",
  "lnp-binding",
]);

const OnboardingMsg = UiSchema.TaggedEnum({
  FinishToAssays: {},
  PickAssay: { assayId: AssayIdSchema },
  OpenFeedback: {},
});

export const OnboardingPage = Html.component({
  name: "OnboardingPage",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: OnboardingMsg,
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({}),
  update: {
    FinishToAssays: ($) =>
      $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to: "/assay" })),
    PickAssay: ($, { assayId }) => {
      const current = appRegistry.get(appWizardAtom);
      if (current.basicInfoSavedSnapshot === null && !isBasicInfoDirty(current)) {
        appStoreActions.setAssayId(assayId);
      }
      return $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to: "/assay" }));
    },
    OpenFeedback: ($) =>
      $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to: "/help-us" })),
  },
  view: (h) =>
    AppShell(h, {
      key: "onboarding-shell",
      left: AppLeft(h),
      leftWidthClass: "w-rail",
      topBar: AppTopBar(h),
      main: AppShell.MainScroll(h, {
        key: "onboarding-scroll",
        contentClass: "max-w-[60rem] items-center px-4 py-6 md:px-12 md:py-10",
        children: AppOnboardingGuideStep(h, {
          onFinishToAssays: OnboardingMsg.FinishToAssays(),
          onOpenFeedback: OnboardingMsg.OpenFeedback(),
          onPickAssay: (assayId) => OnboardingMsg.PickAssay({ assayId }),
        }),
      }),
      right: AppRightPanel(h, {
        children: PanelSection(h, {
          key: "onboarding-actions",
          appearance: "rail",
          title: "Action",
          children: RailControlStack(h).children(
            Button(h, {
              class: "w-full justify-center",
              size: "sm",
              type: "button",
              variant: "outline",
              onPress: OnboardingMsg.OpenFeedback(),
            }).children("Help us improve"),
            Button(h, {
              class: "w-full justify-center",
              size: "sm",
              type: "button",
              onPress: OnboardingMsg.FinishToAssays(),
            }).children("Continue to Assay"),
          ),
        }),
      }),
      rightWidthClass: "w-rail",
    }),
});

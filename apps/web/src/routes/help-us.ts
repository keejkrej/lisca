import { Command, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { CanvasToastStack } from "@lisca/instrument";
import { PanelSection, RailControlStack } from "@lisca/ui/patterns";
import { Button } from "@lisca/ui/primitives";
import { AppShell } from "@lisca/ui/shell";
import { Effect, Schema } from "effect";

import { AppHelpUsView } from "../components/app-help-us-view";
import { AppLeft } from "../components/app-left";
import { AppRightPanel } from "../components/app-right-panel";
import { AppTopBar } from "../components/app-top-bar";
import { AppNavigationMessage, AppNavigationProvider } from "../navigation/app-router";
import {
  buildAppFeedbackIssueUrl,
  formatAppFeedbackMarkdown,
  readAppFeedbackDraft,
  saveAppFeedbackDraft,
} from "../state/app-onboarding";

const HelpUsMsg = UiSchema.TaggedEnum({
  ChangeStudyFocus: { value: Schema.String },
  ChangeMeasurementsNeeded: { value: Schema.String },
  ChangeMissingWorkflow: { value: Schema.String },
  ChangeContact: { value: Schema.String },
  SaveDraft: {},
  CopySummary: {},
  CopySucceeded: { seq: Schema.Number },
  CopyFailed: { seq: Schema.Number },
  ResetCopied: { seq: Schema.Number },
  ExpireStatus: { seq: Schema.Number },
  OpenGitHubIssue: {},
  BackToAssays: {},
});

const CopyMarkdownCmd = Command.make(
  "AppHelpUsCopySummary",
  { args: { markdown: Schema.String, seq: Schema.Number } },
  ({ markdown, seq }) =>
    Effect.tryPromise({
      try: () => navigator.clipboard.writeText(markdown),
      catch: () => undefined,
    }).pipe(
      Effect.as(HelpUsMsg.CopySucceeded({ seq })),
      Effect.catch(() => Effect.succeed(HelpUsMsg.CopyFailed({ seq }))),
    ),
);

const ResetCopiedCmd = Command.make(
  "AppHelpUsResetCopied",
  { args: { seq: Schema.Number } },
  ({ seq }) => Effect.sleep("1800 millis").pipe(Effect.as(HelpUsMsg.ResetCopied({ seq }))),
);

const ExpireStatusCmd = Command.make(
  "AppHelpUsExpireStatus",
  { args: { seq: Schema.Number } },
  ({ seq }) => Effect.sleep("2500 millis").pipe(Effect.as(HelpUsMsg.ExpireStatus({ seq }))),
);

export const HelpUsPage = Html.component({
  name: "HelpUsPage",
  props: Schema.Struct({}),
  model: Schema.Struct({
    studyFocus: Schema.String,
    measurementsNeeded: Schema.String,
    missingWorkflow: Schema.String,
    contact: Schema.String,
    savedAt: Schema.NullOr(Schema.String),
    copied: Schema.Boolean,
    copiedSeq: Schema.Number,
    statusMessage: Schema.NullOr(Schema.String),
    statusSeq: Schema.Number,
  }),
  message: HelpUsMsg,
  restore: (model) => ({
    ...model,
    copied: false,
    statusMessage: null,
  }),
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => {
    const initialDraft = readAppFeedbackDraft();
    return {
      studyFocus: initialDraft.studyFocus,
      measurementsNeeded: initialDraft.measurementsNeeded,
      missingWorkflow: initialDraft.missingWorkflow,
      contact: initialDraft.contact,
      savedAt: initialDraft.updatedAt,
      copied: false,
      copiedSeq: 0,
      statusMessage: null,
      statusSeq: 0,
    };
  },
  update: {
    ChangeStudyFocus: ($, { value }) => $.evolve({ studyFocus: value }),
    ChangeMeasurementsNeeded: ($, { value }) => $.evolve({ measurementsNeeded: value }),
    ChangeMissingWorkflow: ($, { value }) => $.evolve({ missingWorkflow: value }),
    ChangeContact: ($, { value }) => $.evolve({ contact: value }),
    SaveDraft: ($) => {
      const saved = saveAppFeedbackDraft({
        studyFocus: $.model.studyFocus,
        measurementsNeeded: $.model.measurementsNeeded,
        missingWorkflow: $.model.missingWorkflow,
        contact: $.model.contact,
      });
      const nextSeq = $.model.statusSeq + 1;
      return $.evolve({
        savedAt: saved.updatedAt,
        statusMessage: "Saved feedback draft locally.",
        statusSeq: nextSeq,
      }).run(ExpireStatusCmd.make({ seq: nextSeq }));
    },
    CopySummary: ($) => {
      const payload = {
        studyFocus: $.model.studyFocus,
        measurementsNeeded: $.model.measurementsNeeded,
        missingWorkflow: $.model.missingWorkflow,
        contact: $.model.contact,
      };
      const saved = saveAppFeedbackDraft(payload);
      const markdown = formatAppFeedbackMarkdown(payload);
      const nextStatusSeq = $.model.statusSeq + 1;
      return $.evolve({
        savedAt: saved.updatedAt,
        statusMessage: "Saved feedback draft locally.",
        statusSeq: nextStatusSeq,
      }).run(CopyMarkdownCmd.make({ markdown, seq: nextStatusSeq + 1 }));
    },
    CopySucceeded: ($, { seq }) => {
      const nextCopiedSeq = $.model.copiedSeq + 1;
      return $.evolve({
        copied: true,
        copiedSeq: nextCopiedSeq,
        statusMessage: "Copied feedback summary to clipboard.",
        statusSeq: seq,
      }).run(ResetCopiedCmd.make({ seq: nextCopiedSeq }), ExpireStatusCmd.make({ seq }));
    },
    CopyFailed: ($, { seq }) =>
      $.evolve({
        statusMessage: "Could not copy summary to clipboard.",
        statusSeq: seq,
      }).run(ExpireStatusCmd.make({ seq })),
    ResetCopied: ($, { seq }) =>
      $.model.copiedSeq === seq ? $.evolve({ copied: false }) : $.model,
    ExpireStatus: ($, { seq }) =>
      $.model.statusSeq === seq ? $.evolve({ statusMessage: null }) : $.model,
    OpenGitHubIssue: ($) => {
      const payload = {
        studyFocus: $.model.studyFocus,
        measurementsNeeded: $.model.measurementsNeeded,
        missingWorkflow: $.model.missingWorkflow,
        contact: $.model.contact,
      };
      const saved = saveAppFeedbackDraft(payload);
      const url = buildAppFeedbackIssueUrl(payload);
      if (typeof window !== "undefined") {
        window.open(url, "_blank", "noopener,noreferrer");
      }
      const nextSeq = $.model.statusSeq + 1;
      return $.evolve({
        savedAt: saved.updatedAt,
        statusMessage: "Saved feedback draft locally.",
        statusSeq: nextSeq,
      }).run(ExpireStatusCmd.make({ seq: nextSeq }));
    },
    BackToAssays: ($) =>
      $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to: "/assay" })),
  },
  view: (h, model) => {
    const toasts = model.statusMessage
      ? [
          model.statusMessage.startsWith("Could not")
            ? { text: model.statusMessage, tone: "error" as const }
            : { text: model.statusMessage },
        ]
      : [];

    return AppShell(h, {
      key: "help-us-shell",
      left: AppLeft(h),
      leftWidthClass: "w-rail",
      topBar: AppTopBar(h),
      main: [
        CanvasToastStack(h, { messages: toasts }),
        AppShell.MainScroll(h, {
          key: "help-us-scroll",
          contentClass: "max-w-[52rem] items-center px-4 py-6 md:px-12 md:py-10",
          children: AppHelpUsView(h, {
            contact: model.contact,
            copied: model.copied,
            measurementsNeeded: model.measurementsNeeded,
            missingWorkflow: model.missingWorkflow,
            savedAt: model.savedAt,
            studyFocus: model.studyFocus,
            onBackToAssays: HelpUsMsg.BackToAssays(),
            onChangeContact: (value) => HelpUsMsg.ChangeContact({ value }),
            onChangeMeasurementsNeeded: (value) => HelpUsMsg.ChangeMeasurementsNeeded({ value }),
            onChangeMissingWorkflow: (value) => HelpUsMsg.ChangeMissingWorkflow({ value }),
            onChangeStudyFocus: (value) => HelpUsMsg.ChangeStudyFocus({ value }),
            onCopySummary: HelpUsMsg.CopySummary(),
            onOpenGitHubIssue: HelpUsMsg.OpenGitHubIssue(),
            onSaveDraft: HelpUsMsg.SaveDraft(),
          }),
        }),
      ],
      right: AppRightPanel(h, {
        children: PanelSection(h, {
          key: "help-us-actions",
          appearance: "rail",
          title: "Action",
          children: RailControlStack(h).children(
            Button(h, {
              class: "w-full justify-center",
              size: "sm",
              type: "button",
              variant: "outline",
              onPress: HelpUsMsg.SaveDraft(),
            }).children("Save"),
            Button(h, {
              class: "w-full justify-center",
              size: "sm",
              type: "button",
              variant: "outline",
              onPress: HelpUsMsg.CopySummary(),
            }).children(model.copied ? "Copied" : "Copy summary"),
            Button(h, {
              class: "w-full justify-center",
              size: "sm",
              type: "button",
              variant: "outline",
              onPress: HelpUsMsg.OpenGitHubIssue(),
            }).children("Open GitHub issue"),
            Button(h, {
              class: "w-full justify-center",
              size: "sm",
              type: "button",
              onPress: HelpUsMsg.BackToAssays(),
            }).children("Continue"),
          ),
        }),
      }),
      rightWidthClass: "w-rail",
    });
  },
});

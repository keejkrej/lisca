import { Command, Subscription, UiSchema, type View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import type { AlignUiState, StateUpdater } from "@lisca/client/atoms/align-ui";
import type { AppWizardData } from "@lisca/client/atoms/app-ui";
import { runClientEffect } from "@lisca/client/runtime";
import { resumeAppPendingRuns } from "@lisca/client/session/resume-pending-runs";
import { restoreAppWorkSession } from "@lisca/client/session/app-work-session-restore";
import { createSubscriptionOwner } from "@lisca/client/session/subscription-owner";
import type { AnalysisProgress } from "@lisca/contracts";
import type { AppAssayJson } from "@lisca/contracts/assay";
import {
  ShellServerProvider,
  ShellWorkspaceProvider,
  ShellWorkspaceReceives,
} from "@lisca/ui/shell";
import { Effect, Queue, Schema, Stream } from "effect";

import { appMockAssayPath } from "../api/app-mock";
import { appClient } from "../api/app-port";
import { invalidateRoiWorkspaceAtom } from "../atoms/app-query-atoms";
import { readAppAlignSession, appAlignUiActions, appAlignUiAtom } from "../state/app-align-store";
import {
  appAnnotateUiActions,
  appAnnotateUiAtom,
  type AppAnnotateStoreState,
} from "../state/app-annotate-store";
import { bindAppCropRefresh, bindAppCropSettled } from "../state/app-crop-watch";
import { setAppAtom, appRegistry } from "../state/app-registry";
import { AppNavigationMessage, AppNavigationProvider } from "../navigation/app-router";
import {
  getActiveAppSession,
  setActiveAppSession,
  type AppSessionContextValue,
} from "../state/app-session-context";
import { parseAppAssayJson, appWizardActions, appWizardAtom } from "../state/app-store";

/** Cold `cargo watch` can take minutes. Once the server is up, a bad file should stop. */
const MOCK_OPEN_RETRY_MS = 1_000;
const MOCK_OPEN_COLD_ATTEMPTS = 180;
const MOCK_OPEN_READY_ATTEMPTS = 5;

/** Vite opens `/`, which redirects to Assay. Leave a later page alone on refresh. */
function appMockStartsOnAssay(): boolean {
  if (typeof window === "undefined") return false;
  const hash = window.location.hash;
  return (
    hash === "" ||
    hash === "#" ||
    hash === "#/" ||
    hash === "#/assay" ||
    hash.startsWith("#/onboarding")
  );
}

async function restoreAppSession(
  assayJsonPath: string,
  setWizard: (update: StateUpdater<AppWizardData>) => void,
  setAlignUi: (update: StateUpdater<AlignUiState>) => void,
  setAnnotateUi: (update: StateUpdater<AppAnnotateStoreState>) => void,
  setShellWorkspacePath: (path: string | null) => void,
  attachPendingRuns: (workspacePath: string) => Promise<void>,
): Promise<AppAssayJson> {
  let loaded: AppAssayJson | undefined;
  await restoreAppWorkSession({
    assayJsonPath,
    readAssayJson: async (path) => {
      const contents = await runClientEffect(appClient.readTextFile(path));
      loaded = parseAppAssayJson(contents);
      return loaded;
    },
    loadAssayJson: (assayJson) => appWizardActions.loadAssayJson(setWizard, assayJson),
    setShellWorkspacePath,
    setAlignWorkspacePath: (path) => appAlignUiActions.setWorkspacePath(setAlignUi, path),
    setAnnotateWorkspacePath: (path) => appAnnotateUiActions.setWorkspacePath(setAnnotateUi, path),
    setAlignSource: (source) => appAlignUiActions.setSource(setAlignUi, source),
    // Reattach in the background: a lookup failure must not block opening the assay.
    resumePendingRuns: async (workspacePath) => {
      void attachPendingRuns(workspacePath).catch(() => undefined);
    },
  });
  return loaded!;
}

const WorkSessionGateMsg = UiSchema.TaggedEnum({
  SetShellWorkspacePath: { path: Schema.NullOr(Schema.String) },
  Navigate: { to: Schema.String, replace: Schema.optional(Schema.Boolean) },
  MockAttemptRequested: {},
  MockAttemptFinished: { ok: Schema.Boolean },
});

const TryOpenMockAssayCmd = Command.make(
  "AppMockOpenAssay",
  { args: { path: Schema.String } },
  ({ path }) =>
    Effect.tryPromise({
      try: async () => {
        await getActiveAppSession().openAssay(path);
        return true;
      },
      catch: () => false,
    }).pipe(
      Effect.catch(() => Effect.succeed(false)),
      Effect.map((ok) => WorkSessionGateMsg.MockAttemptFinished({ ok })),
    ),
);

const ScheduleMockRetryCmd = Command.make("AppMockRetryDelay", { args: {} }, () =>
  Effect.sleep(`${MOCK_OPEN_RETRY_MS} millis`).pipe(
    Effect.as(WorkSessionGateMsg.MockAttemptRequested()),
  ),
);

const WorkSessionGateHost = Html.component({
  name: "AppWorkSessionGate",
  props: Schema.Struct({}),
  model: Schema.Struct({
    coldAttempts: Schema.Number,
    readyAttempts: Schema.Number,
    mockDone: Schema.Boolean,
  }),
  message: WorkSessionGateMsg,
  reads: {
    server: ShellServerProvider,
    workspace: ShellWorkspaceProvider,
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({
    coldAttempts: 0,
    readyAttempts: 0,
    mockDone: appMockAssayPath() === null,
  }),
  update: {
    SetShellWorkspacePath: ($, { path }) =>
      $.send(ShellWorkspaceProvider, ShellWorkspaceReceives.SetWorkspacePath({ path })),
    Navigate: ($, { to, replace }) =>
      $.send(
        AppNavigationProvider,
        AppNavigationMessage.Navigate({
          to,
          ...(replace !== undefined ? { replace } : {}),
        }),
      ),
    MockAttemptRequested: ($) => {
      const mockPath = appMockAssayPath();
      if ($.model.mockDone || !mockPath) return $.model;
      return $.run(TryOpenMockAssayCmd.make({ path: mockPath }));
    },
    MockAttemptFinished: ($, { ok }) => {
      if (ok) {
        const startsOnAssay =
          $.reads.nav.pathname === "/assay" ||
          $.reads.nav.pathname === "/onboarding" ||
          appMockStartsOnAssay();
        return startsOnAssay
          ? $.evolve({ mockDone: true }).send(
              AppNavigationProvider,
              AppNavigationMessage.Navigate({ to: "/metadata", replace: true }),
            )
          : $.evolve({ mockDone: true });
      }
      if ($.reads.server.state === "open") {
        const readyAttempts = $.model.readyAttempts + 1;
        if (readyAttempts >= MOCK_OPEN_READY_ATTEMPTS) {
          return $.evolve({ readyAttempts, mockDone: true });
        }
        return $.evolve({ readyAttempts }).run(ScheduleMockRetryCmd.make());
      }
      const coldAttempts = $.model.coldAttempts + 1;
      if (coldAttempts >= MOCK_OPEN_COLD_ATTEMPTS) {
        return $.evolve({ coldAttempts, mockDone: true });
      }
      return $.evolve({ coldAttempts }).run(ScheduleMockRetryCmd.make());
    },
  },
  subscriptions: () => [
    Subscription.make("app-work-session-lifecycle", "mounted", () =>
      Stream.callback<typeof WorkSessionGateMsg.Type>((queue) => {
        const pendingRunSubscription = createSubscriptionOwner();
        const setWizard = (update: StateUpdater<AppWizardData>) =>
          setAppAtom(appWizardAtom, update);
        const setAlignUi = (update: StateUpdater<AlignUiState>) =>
          setAppAtom(appAlignUiAtom, update);
        const setAnnotateUi = (update: StateUpdater<AppAnnotateStoreState>) =>
          setAppAtom(appAnnotateUiAtom, update);
        const invalidateRoi = (workspacePath: string) => {
          appRegistry.set(invalidateRoiWorkspaceAtom, workspacePath);
        };

        const setShellWorkspacePath = (path: string | null) => {
          Queue.offerUnsafe(queue, WorkSessionGateMsg.SetShellWorkspacePath({ path }));
        };

        const releaseCropRefresh = bindAppCropRefresh((workspacePath) => {
          const currentAnnotate = appRegistry.get(appAnnotateUiAtom);
          if (currentAnnotate.workspacePath === workspacePath) {
            appAnnotateUiActions.setAnalysisResultFiles(setAnnotateUi, []);
          }
          invalidateRoi(workspacePath);
        });
        const releaseCropSettled = bindAppCropSettled((progress, cropWorkspace) => {
          const current = appRegistry.get(appAlignUiAtom);
          if (current.workspacePath !== cropWorkspace) return;
          const activeId = current.cropProgress?.requestId;
          if (activeId != null && activeId !== progress.requestId) return;
          appAlignUiActions.setCropProgress(setAlignUi, progress);
        });

        const attachPendingRuns = async (workspacePath: string) => {
          await pendingRunSubscription.replace(() =>
            resumeAppPendingRuns({
              client: appClient,
              workspacePath,
              onCropProgress: (progress) => appAlignUiActions.setCropProgress(setAlignUi, progress),
              onRestoredCropTerminal: (progress) => {
                if (progress.status === "error") {
                  appAlignUiActions.setError(
                    setAlignUi,
                    progress.error ?? progress.message ?? "Crop failed",
                  );
                } else {
                  appAlignUiActions.setStatus(setAlignUi, progress.message ?? "Crop finished");
                }
                invalidateRoi(workspacePath);
              },
              onAnalysisProgress: (progress: AnalysisProgress) => {
                appAnnotateUiActions.setAnalysisProgress(setAnnotateUi, progress);
                if (progress.resultFiles && progress.resultFiles.length > 0) {
                  appAnnotateUiActions.setAnalysisResultFiles(setAnnotateUi, progress.resultFiles);
                }
                if (progress.status === "completed" || progress.status === "error") {
                  invalidateRoi(workspacePath);
                }
              },
            }),
          );
        };

        const openAssay = (assayJsonPath: string) =>
          restoreAppSession(
            assayJsonPath,
            setWizard,
            setAlignUi,
            setAnnotateUi,
            setShellWorkspacePath,
            attachPendingRuns,
          );

        const sessionValue: AppSessionContextValue = {
          openAssay,
          navigate: (to) => {
            Queue.offerUnsafe(queue, WorkSessionGateMsg.Navigate({ to }));
          },
        };
        setActiveAppSession(sessionValue);

        const mockAssayPath = appMockAssayPath();
        const alignSession = readAppAlignSession();
        if (alignSession) {
          appAlignUiActions.setSpacingZoomLocked(setAlignUi, alignSession.spacingZoomLocked);
          appAlignUiActions.setPatternZoomLocked(setAlignUi, alignSession.patternZoomLocked);
        }
        // The mock opens its fixture once the server answers. A saved session would
        // flash a different workspace first.
        if (!mockAssayPath && alignSession?.workspacePath) {
          setShellWorkspacePath(alignSession.workspacePath);
          void attachPendingRuns(alignSession.workspacePath);
        }
        if (mockAssayPath) {
          Queue.offerUnsafe(queue, WorkSessionGateMsg.MockAttemptRequested());
        }

        return Effect.addFinalizer(() =>
          Effect.sync(() => {
            releaseCropRefresh();
            releaseCropSettled();
            pendingRunSubscription.clear();
            setActiveAppSession(null);
          }),
        );
      }),
    ),
  ],
  parts: () => ({}),
});

export type AppWorkSessionGateOptions<M, R = never> = {
  readonly key?: string | undefined;
  readonly children: View.Input<M, R>;
};

export function AppWorkSessionGate<M, R = never>(
  h: Html.H<M>,
  options: AppWorkSessionGateOptions<M, R>,
) {
  return WorkSessionGateHost(h, {
    ...(options.key !== undefined ? { key: options.key } : {}),
    props: {},
    view: () => h.div.class("contents").children(options.children),
  });
}

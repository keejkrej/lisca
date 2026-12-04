import { Router, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { ASSAY_TYPE } from "@lisca/contracts/assay";
import { Schema } from "effect";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";

import {
  AppNavigationMessage,
  AppNavigationProvider,
  AppRoute,
  appRouteForPath,
} from "../src/navigation/app-router";
import { resetAppRegistry, appRegistry } from "../src/state/app-registry";
import {
  createInitialAppWizardState,
  isBasicInfoDirty,
  appWizardAtom,
} from "../src/state/app-store";
import {
  cleanupMounted,
  clickElement,
  flushMicrotasks,
  mountTest,
  waitForCondition,
} from "./render-helper";

type WizardState = ReturnType<typeof createInitialAppWizardState>;

const save = vi.hoisted(() => ({
  assayJsonExists: vi.fn(async (_saveTo: string) => false),
  writeAppAssayJson: vi.fn(async (_saveTo: string, _json: unknown) => undefined),
}));

const workSession = vi.hoisted(() => ({ touchAppWorkSessionFromAssayPath: vi.fn() }));
const memory = vi.hoisted(() => ({ recordAppAssayMemory: vi.fn() }));

vi.mock("../src/utils/save-app-assay", () => ({
  assayJsonExists: save.assayJsonExists,
  writeAppAssayJson: save.writeAppAssayJson,
}));

vi.mock("../src/utils/app-memory", () => ({
  recordAppAssayMemory: memory.recordAppAssayMemory,
}));

vi.mock("@lisca/client/session/work-session", async (importOriginal) => {
  const actual = (await importOriginal()) as typeof import("@lisca/client/session/work-session");
  return {
    ...actual,
    touchAppWorkSessionFromAssayPath: workSession.touchAppWorkSessionFromAssayPath,
  };
});

import { AppMetadataLeaveGuard } from "../src/components/app-metadata-leave-guard";

const TriggerMsg = UiSchema.TaggedEnum({
  Leave: {},
});

const LeaveHarness = Html.component({
  name: "LeaveGuardHarness",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: TriggerMsg,
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({}),
  update: {
    Leave: ($) => $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to: "/align" })),
  },
  view: (h) =>
    h.div.children(
      AppMetadataLeaveGuard(h),
      h.output.attr("data-testid", "pathname").children(h.reads.nav.pathname),
      h.output.attr("data-testid", "pending").children(h.reads.nav.pendingLeaveTo ?? ""),
      h.button
        .attr("type", "button")
        .attr("data-testid", "trigger-leave")
        .on("click", TriggerMsg.Leave())
        .children("Leave"),
    ),
});

const GuardHost = Html.component({
  name: "LeaveGuardTestHost",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: Schema.Never,
}).make({
  init: () => ({}),
  update: {},
  view: (h) =>
    AppNavigationProvider(h, {
      props: { initialRoute: appRouteForPath("/metadata") },
      view: () => LeaveHarness(h, { props: {} }),
    }),
});

function dirtyWizard(overrides: Partial<WizardState> = {}): WizardState {
  return { ...createInitialAppWizardState(), name: "A", ...overrides };
}

function findDialogByTitle(title: string): HTMLElement | undefined {
  return Array.from(document.querySelectorAll<HTMLElement>('[role="dialog"]')).find((dialog) => {
    const labelledBy = dialog.getAttribute("aria-labelledby");
    if (labelledBy) {
      const heading = document.getElementById(labelledBy);
      if (heading?.textContent?.trim() === title) return true;
    }
    return dialog.getAttribute("aria-label") === title;
  });
}

function findButton(root: ParentNode, label: string): HTMLButtonElement | undefined {
  return Array.from(root.querySelectorAll("button")).find(
    (button) => (button.getAttribute("aria-label") ?? button.textContent?.trim()) === label,
  );
}

async function mountGuard(state: WizardState) {
  appRegistry.set(appWizardAtom, state);
  const routerLayer = Router.memory({ routes: AppRoute, url: "/metadata" });
  const mounted = await mountTest(GuardHost, {}, { layer: routerLayer });
  const triggerLeave = () => {
    const btn = mounted.container.querySelector<HTMLButtonElement>('[data-testid="trigger-leave"]');
    if (!btn) throw new Error("trigger-leave button not found");
    clickElement(btn);
  };
  const pathname = () =>
    mounted.container.querySelector('[data-testid="pathname"]')?.textContent ?? "";
  const pending = () =>
    mounted.container.querySelector('[data-testid="pending"]')?.textContent ?? "";
  return { ...mounted, triggerLeave, pathname, pending };
}

beforeEach(() => {
  resetAppRegistry();
  save.assayJsonExists.mockResolvedValue(false);
  save.writeAppAssayJson.mockResolvedValue(undefined);
});

afterEach(async () => {
  await cleanupMounted();
  vi.clearAllMocks();
  resetAppRegistry();
});

describe("AppMetadataLeaveGuard save guard", () => {
  it("surfaces a clear error and stays blocked when Save is clicked without a workspace folder", async () => {
    const { triggerLeave, pathname, pending } = await mountGuard(
      dirtyWizard({ workspacePath: "" }),
    );
    triggerLeave();

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    expect(pending()).toBe("/align");

    clickElement(findButton(document, "Save")!);

    const alert = await waitForCondition(() => document.querySelector('[role="alert"]'));
    expect(alert.textContent).toMatch(/Pick a workspace folder before saving/i);

    expect(save.writeAppAssayJson).not.toHaveBeenCalled();
    expect(save.assayJsonExists).not.toHaveBeenCalled();
    expect(pathname()).toBe("/metadata");
    expect(pending()).toBe("/align");

    const saveButton = findButton(document, "Save")!;
    expect(saveButton.disabled).toBe(false);
  });

  it("writes assay.json and proceeds when Save succeeds on a dirty wizard", async () => {
    const { triggerLeave, pathname, pending } = await mountGuard(
      dirtyWizard({ workspacePath: "/assays/run-1" }),
    );
    triggerLeave();

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    clickElement(findButton(document, "Save")!);

    await waitForCondition(
      () => save.writeAppAssayJson.mock.calls.length === 1 && pathname() === "/align",
    );
    expect(pending()).toBe("");
    expect(save.assayJsonExists).toHaveBeenCalledWith("/assays/run-1");
    expect(save.assayJsonExists).toHaveBeenCalledTimes(1);
    expect(save.writeAppAssayJson).toHaveBeenCalledWith("/assays/run-1", expect.anything());
    expect(workSession.touchAppWorkSessionFromAssayPath).toHaveBeenCalledWith(
      "/assays/run-1/assay.json",
      "A",
    );
    expect(memory.recordAppAssayMemory).toHaveBeenCalledWith(
      "/assays/run-1/assay.json",
      expect.objectContaining({ name: "A", workspace: { path: "/assays/run-1" } }),
    );
    expect(appRegistry.get(appWizardAtom).basicInfoSavedSnapshot).not.toBeNull();
  });

  it("prompts to overwrite and then saves when assay.json already exists", async () => {
    save.assayJsonExists.mockResolvedValue(true);
    const { triggerLeave, pathname, pending } = await mountGuard(
      dirtyWizard({ workspacePath: "/existing" }),
    );
    triggerLeave();

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    clickElement(findButton(document, "Save")!);

    await waitForCondition(() => findDialogByTitle("Assay already saved here"));
    expect(findDialogByTitle("Metadata changed")).toBeUndefined();
    expect(save.writeAppAssayJson).not.toHaveBeenCalled();
    expect(pathname()).toBe("/metadata");
    expect(pending()).toBe("/align");

    clickElement(findButton(document, "Overwrite")!);

    await waitForCondition(
      () => save.writeAppAssayJson.mock.calls.length === 1 && pathname() === "/align",
    );
    expect(save.assayJsonExists).toHaveBeenCalledTimes(1);
    expect(save.writeAppAssayJson).toHaveBeenCalledWith("/existing", expect.anything());
    expect(appRegistry.get(appWizardAtom).basicInfoSavedSnapshot).not.toBeNull();
  });

  it("proceeds without writing when the user skips saving", async () => {
    const { triggerLeave, pathname, pending } = await mountGuard(
      dirtyWizard({ workspacePath: "" }),
    );
    triggerLeave();

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    clickElement(findButton(document, "Skip Save")!);

    await waitForCondition(() => pathname() === "/align");
    expect(pending()).toBe("");
    expect(save.writeAppAssayJson).not.toHaveBeenCalled();
  });

  it("resets the blocker without writing when the user cancels", async () => {
    const { triggerLeave, pathname, pending } = await mountGuard(
      dirtyWizard({ workspacePath: "" }),
    );
    triggerLeave();

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    clickElement(findButton(document, "Cancel")!);

    await waitForCondition(() => pending() === "");
    await flushMicrotasks();
    expect(pathname()).toBe("/metadata");
    expect(findDialogByTitle("Metadata changed")).toBeUndefined();
    expect(save.writeAppAssayJson).not.toHaveBeenCalled();
  });

  it("clears a stale save error after retrying Save with a workspace folder picked", async () => {
    const { triggerLeave, pathname, pending } = await mountGuard(
      dirtyWizard({ workspacePath: "" }),
    );
    triggerLeave();

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    clickElement(findButton(document, "Save")!);
    const alert = await waitForCondition(() => document.querySelector('[role="alert"]'));
    expect(alert.textContent).toMatch(/workspace folder before saving/i);

    clickElement(findButton(document, "Cancel")!);
    await waitForCondition(() => pending() === "");

    appRegistry.set(appWizardAtom, dirtyWizard({ workspacePath: "/picked" }));
    triggerLeave();

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    expect(document.querySelector('[role="alert"]')).toBeNull();

    clickElement(findButton(document, "Save")!);
    await waitForCondition(
      () => save.writeAppAssayJson.mock.calls.length === 1 && pathname() === "/align",
    );

    expect(document.querySelector('[role="alert"]')).toBeNull();
    expect(appRegistry.get(appWizardAtom).basicInfoSavedSnapshot).not.toBeNull();
  });
});

describe("AppMetadataLeaveGuard dirty trigger", () => {
  it("marks the wizard dirty when a non-default assay is picked without a workspace folder", () => {
    const initial = createInitialAppWizardState();
    expect(isBasicInfoDirty(initial)).toBe(false);

    const killing: WizardState = {
      ...initial,
      assayId: ASSAY_TYPE.KILLING_DEATH_REPORTER,
      analysis: null,
    };
    expect(killing.workspacePath).toBe("");
    expect(isBasicInfoDirty(killing)).toBe(true);
  });
});

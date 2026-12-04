import { Router, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Schema } from "effect";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";

import {
  AppNavigationMessage,
  AppNavigationProvider,
  AppRoute,
  appRouteForPath,
} from "../src/navigation/app-router";
import { resetAppRegistry, appRegistry } from "../src/state/app-registry";
import { createInitialAppWizardState, appWizardAtom } from "../src/state/app-store";
import { cleanupMounted, clickElement, mountTest, waitForCondition } from "./render-helper";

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

import {
  AppMetadataLeaveGuard,
  shouldGuardMetadataLeave,
} from "../src/components/app-metadata-leave-guard";

type WizardState = ReturnType<typeof createInitialAppWizardState>;

function dirtyWizard(overrides: Partial<WizardState> = {}): WizardState {
  return { ...createInitialAppWizardState(), name: "A", ...overrides };
}

const NavMsg = UiSchema.TaggedEnum({
  GoTo: { to: Schema.String },
});

const RouterLayout = Html.component({
  name: "MetadataLeaveGuardRouterLayout",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: NavMsg,
  reads: {
    nav: AppNavigationProvider,
  },
}).make({
  init: () => ({}),
  update: {
    GoTo: ($, { to }) => $.send(AppNavigationProvider, AppNavigationMessage.Navigate({ to })),
  },
  view: (h) => {
    const pathname = h.reads.nav.pathname;
    return h.div.children(
      AppMetadataLeaveGuard(h),
      h.output.attr("data-testid", "pathname").children(pathname),
      pathname === "/metadata" ? h.div.children("Metadata page") : undefined,
      pathname === "/align" ? h.div.children("Align page") : undefined,
      h.button
        .attr("type", "button")
        .attr("data-testid", "go-align")
        .on("click", NavMsg.GoTo({ to: "/align" }))
        .children("Go Align"),
      h.button
        .attr("type", "button")
        .attr("data-testid", "go-metadata")
        .on("click", NavMsg.GoTo({ to: "/metadata" }))
        .children("Go Metadata"),
    );
  },
});

const RouterHost = Html.component({
  name: "MetadataLeaveGuardRouterHost",
  props: Schema.Struct({
    initialPath: Schema.String,
  }),
  model: Schema.Struct({}),
  message: Schema.Never,
}).make({
  init: () => ({}),
  update: {},
  view: (h) =>
    AppNavigationProvider(h, {
      props: { initialRoute: appRouteForPath(h.props.initialPath) },
      view: () => RouterLayout(h, { props: {} }),
    }),
});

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

async function mountWithRouter(initialWizard: WizardState, initialPath = "/metadata") {
  appRegistry.set(appWizardAtom, initialWizard);
  const history = Router.memoryHistory(initialPath);
  const routerLayer = Router.memory({ routes: AppRoute, history });
  const mounted = await mountTest(RouterHost, { initialPath }, { layer: routerLayer });
  const pathname = () =>
    mounted.container.querySelector('[data-testid="pathname"]')?.textContent ?? "";
  const navigateTo = (to: "/align" | "/metadata") => {
    const selector = to === "/align" ? '[data-testid="go-align"]' : '[data-testid="go-metadata"]';
    const btn = mounted.container.querySelector<HTMLButtonElement>(selector);
    if (!btn) throw new Error(`Button ${selector} not found`);
    clickElement(btn);
  };
  return { ...mounted, history, pathname, navigateTo };
}

beforeEach(() => {
  resetAppRegistry();
});

afterEach(async () => {
  await cleanupMounted();
  vi.clearAllMocks();
  save.assayJsonExists.mockResolvedValue(false);
  save.writeAppAssayJson.mockResolvedValue(undefined);
  resetAppRegistry();
});

describe("AppMetadataLeaveGuard real-router integration", () => {
  it("parks navigation and surfaces the workspace-folder error when Save is clicked without a folder", async () => {
    const { container, pathname, navigateTo } = await mountWithRouter(
      dirtyWizard({ workspacePath: "" }),
    );

    await waitForCondition(() => container.textContent?.includes("Metadata page"));

    navigateTo("/align");

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    expect(pathname()).toBe("/metadata");

    clickElement(findButton(document, "Save")!);

    const alert = await waitForCondition(() => document.querySelector('[role="alert"]'));
    expect(alert.textContent).toMatch(/Pick a workspace folder before saving/i);

    expect(pathname()).toBe("/metadata");
    expect(save.writeAppAssayJson).not.toHaveBeenCalled();
    expect(save.assayJsonExists).not.toHaveBeenCalled();

    clickElement(findButton(document, "Skip Save")!);
    await waitForCondition(() => pathname() === "/align");
    expect(container.textContent).toContain("Align page");
  });

  it("advances navigation after a successful save on a dirty wizard with a workspace folder", async () => {
    const { container, pathname, navigateTo } = await mountWithRouter(
      dirtyWizard({ workspacePath: "/ws/run-1" }),
    );

    await waitForCondition(() => container.textContent?.includes("Metadata page"));

    navigateTo("/align");

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    expect(pathname()).toBe("/metadata");

    clickElement(findButton(document, "Save")!);

    await waitForCondition(
      () => save.writeAppAssayJson.mock.calls.length === 1 && pathname() === "/align",
    );

    expect(save.assayJsonExists).toHaveBeenCalledWith("/ws/run-1");
    expect(save.writeAppAssayJson).toHaveBeenCalledWith("/ws/run-1", expect.anything());
  });

  it("lets a dirty wizard enter Metadata without asking", async () => {
    const { container, pathname, navigateTo } = await mountWithRouter(
      dirtyWizard({ workspacePath: "/ws/run-1" }),
      "/align",
    );

    await waitForCondition(() => container.textContent?.includes("Align page"));
    navigateTo("/metadata");

    await waitForCondition(() => container.textContent?.includes("Metadata page"));
    expect(pathname()).toBe("/metadata");
    expect(findDialogByTitle("Metadata changed")).toBeUndefined();
  });

  it("guards browser history back navigation when Metadata has unsaved edits", async () => {
    const { container, history, pathname, navigateTo } = await mountWithRouter(
      createInitialAppWizardState(),
      "/align",
    );

    await waitForCondition(() => container.textContent?.includes("Align page"));
    navigateTo("/metadata");
    await waitForCondition(() => pathname() === "/metadata" && history.index() === 1);

    appRegistry.set(appWizardAtom, dirtyWizard({ workspacePath: "/ws/run-1" }));
    history.go(-1);

    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    expect(pathname()).toBe("/metadata");
    expect(history.current().url).toBe("/metadata");
    expect(history.entries()).toEqual(["/align", "/metadata"]);
    expect(history.index()).toBe(1);

    clickElement(findButton(document, "Cancel")!);
    await waitForCondition(() => findDialogByTitle("Metadata changed") === undefined);
    expect(pathname()).toBe("/metadata");

    // A second browser Back navigation while dirty still prompts and honors Skip Save.
    history.go(-1);
    await waitForCondition(() => findDialogByTitle("Metadata changed"));
    clickElement(findButton(document, "Skip Save")!);
    await waitForCondition(() => pathname() === "/align");
    expect(history.current().url).toBe("/align");
  });
});

describe("shouldGuardMetadataLeave", () => {
  it("only guards unsaved changes when leaving Metadata", () => {
    expect(shouldGuardMetadataLeave("/metadata", "/align", true)).toBe(true);
    expect(shouldGuardMetadataLeave("/metadata", "/assay", true)).toBe(true);
    expect(shouldGuardMetadataLeave("/metadata", "/align", false)).toBe(false);
    expect(shouldGuardMetadataLeave("/assay", "/metadata", true)).toBe(false);
    expect(shouldGuardMetadataLeave("/align", "/annotate", true)).toBe(false);
    expect(shouldGuardMetadataLeave("/metadata", "/metadata", true)).toBe(false);
  });
});

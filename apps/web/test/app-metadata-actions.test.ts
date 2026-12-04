import { Html } from "@effect/ui/html";
import { ASSAY_TYPE } from "@lisca/contracts/assay";
import { Schema } from "effect";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";

import { resetAppRegistry, appRegistry } from "../src/state/app-registry";
import {
  createInitialAppWizardState,
  serializeBasicInfoSnapshot,
  appWizardAtom,
} from "../src/state/app-store";
import {
  cleanupMounted,
  clickElement,
  flushMicrotasks,
  keyDownElement,
  mountTest,
  waitForCondition,
} from "./render-helper";

const save = vi.hoisted(() => ({
  assayJsonExists: vi.fn(async (_saveTo: string) => false),
  writeAppAssayJson: vi.fn(async (_saveTo: string, _json: unknown) => undefined),
}));

vi.mock("../src/utils/save-app-assay", () => ({
  assayJsonExists: save.assayJsonExists,
  writeAppAssayJson: save.writeAppAssayJson,
}));

vi.mock("../src/utils/app-memory", () => ({ recordAppAssayMemory: vi.fn() }));

vi.mock("@lisca/client/session/work-session", async (importOriginal) => {
  const actual = (await importOriginal()) as typeof import("@lisca/client/session/work-session");
  return { ...actual, touchAppWorkSessionFromAssayPath: vi.fn() };
});

import { AppMetadataActions } from "../src/components/app-metadata-actions";
import { appPageShortcutPlatform } from "../src/navigation/app-page-shortcuts";

type WizardState = ReturnType<typeof createInitialAppWizardState>;

const ActionsHost = Html.component({
  name: "AppMetadataActionsTestHost",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: Schema.Never,
}).make({
  init: () => ({}),
  update: {},
  view: (h) => AppMetadataActions(h),
});

function wizard(overrides: Partial<WizardState> = {}): WizardState {
  return {
    ...createInitialAppWizardState(),
    assayId: ASSAY_TYPE.TRANSFECTION,
    name: "TF84",
    workspacePath: "/data/ws",
    ...overrides,
  };
}

async function mountActions(state: WizardState) {
  appRegistry.set(appWizardAtom, state);
  return mountTest(ActionsHost, {});
}

function findButton(root: ParentNode, label: string): HTMLButtonElement | undefined {
  return Array.from(root.querySelectorAll("button")).find(
    (button) => (button.getAttribute("aria-label") ?? button.textContent?.trim()) === label,
  );
}

beforeEach(() => {
  resetAppRegistry();
  save.assayJsonExists.mockResolvedValue(false);
  save.writeAppAssayJson.mockClear();
});

afterEach(async () => {
  await cleanupMounted();
  resetAppRegistry();
});

describe("AppMetadataActions", () => {
  it("always saves on click, with or without changes", async () => {
    const base = wizard();
    const { container } = await mountActions({
      ...base,
      basicInfoSavedSnapshot: serializeBasicInfoSnapshot(base),
    });

    const button = findButton(container, "Save")!;
    expect(button).toBeTruthy();
    expect(button.disabled).toBe(false);
    clickElement(button);

    await waitForCondition(() => save.writeAppAssayJson.mock.calls.length === 1);
    expect(save.writeAppAssayJson.mock.calls[0]![0]).toBe("/data/ws");
    expect(findButton(container, "Save")).toBe(button);
    await waitForCondition(() => container.textContent?.includes("Saved assay"));
  });

  it("asks before overwriting an existing assay.json, including a loaded one", async () => {
    save.assayJsonExists.mockResolvedValue(true);
    const base = wizard();
    await mountActions({
      ...base,
      name: "TF84 renamed",
      basicInfoSavedSnapshot: serializeBasicInfoSnapshot(base),
    });

    clickElement(findButton(document, "Save")!);
    await waitForCondition(() => document.body.textContent?.includes("Assay already saved here"));
    expect(save.writeAppAssayJson).not.toHaveBeenCalled();

    const overwriteButton = await waitForCondition(() => findButton(document, "Overwrite"));
    clickElement(overwriteButton);

    await waitForCondition(() => save.writeAppAssayJson.mock.calls.length === 1);
    expect(save.writeAppAssayJson.mock.calls[0]![1]).toMatchObject({ name: "TF84 renamed" });
  });

  it("saves on the platform save chord", async () => {
    const base = wizard();
    await mountActions({ ...base, basicInfoSavedSnapshot: serializeBasicInfoSnapshot(base) });
    await flushMicrotasks();
    const platform = appPageShortcutPlatform();
    keyDownElement(window, "s", {
      metaKey: platform === "mac",
      ctrlKey: platform !== "mac",
    });
    await waitForCondition(() => save.writeAppAssayJson.mock.calls.length === 1);
  });
});

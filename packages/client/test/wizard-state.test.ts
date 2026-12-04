import { describe, expect, test } from "vite-plus/test";

import {
  createInitialAppWizardState,
  isBasicInfoDirty as isAppWizardDirty,
  appWizardActions,
} from "../src/atoms/app-ui";
import { isBasicInfoDirty, serializeBasicInfoSnapshot } from "../src/app/wizard-state";

describe("basic info leave guard snapshot", () => {
  test("is not dirty on initial wizard state", () => {
    const initial = createInitialAppWizardState();
    expect(
      isBasicInfoDirty(initial, serializeBasicInfoSnapshot(createInitialAppWizardState())),
    ).toBe(false);
  });

  test("is dirty after editing basic info", () => {
    const initial = createInitialAppWizardState();
    const edited = {
      ...initial,
      name: "Experiment A",
    };
    expect(
      isBasicInfoDirty(edited, serializeBasicInfoSnapshot(createInitialAppWizardState())),
    ).toBe(true);
  });

  test("is not dirty after marking saved snapshot", () => {
    const initial = createInitialAppWizardState();
    const edited = {
      ...initial,
      name: "Experiment A",
      basicInfoSavedSnapshot: serializeBasicInfoSnapshot({
        ...initial,
        name: "Experiment A",
      }),
    };
    expect(
      isBasicInfoDirty(edited, serializeBasicInfoSnapshot(createInitialAppWizardState())),
    ).toBe(false);
  });

  test("a blank assay of any type is not dirty, and New resets to one", () => {
    let state = { ...createInitialAppWizardState(), name: "TF84", workspacePath: "/data/ws" };
    const set = (update: typeof state | ((current: typeof state) => typeof state)) => {
      state = typeof update === "function" ? update(state) : update;
    };
    expect(isAppWizardDirty(state)).toBe(true);

    appWizardActions.newAssay(set, "killing-death-reporter");
    expect(state.assayId).toBe("killing-death-reporter");
    expect(state.name).toBe("");
    expect(state.workspacePath).toBe("");
    expect(state.basicInfoSavedSnapshot).toBeNull();
    expect(isAppWizardDirty(state)).toBe(false);

    appWizardActions.newAssay(set, "transfection");
    expect(isAppWizardDirty(state)).toBe(false);
  });
});

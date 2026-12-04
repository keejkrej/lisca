import { ASSAY_TYPE } from "@lisca/contracts/assay";
import { configureLiscaStorage, type LiscaStorageAdapter } from "@lisca/utils";
import { beforeEach, describe, expect, test } from "vite-plus/test";

import {
  buildAppAssayJsonFromWizard,
  createInitialAppWizardState,
  readAppSession,
  appWizardActions,
  type AppWizardState,
} from "../src/atoms/app-ui";

type StateUpdater<T> = T | ((current: T) => T);

function createMemoryStorage(): LiscaStorageAdapter {
  const items = new Map<string, string>();
  return {
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => {
      items.set(key, value);
    },
    removeItem: (key) => {
      items.delete(key);
    },
  };
}

function drive(initial: AppWizardState) {
  let state = initial;
  const set = (update: StateUpdater<AppWizardState>) => {
    state = typeof update === "function" ? update(state) : update;
  };
  return { set, get: () => state };
}

describe("setAssayId interval handling", () => {
  beforeEach(() => {
    configureLiscaStorage({ session: createMemoryStorage() });
  });

  test("wizard seeds with the transfection default assay and 10 min interval", () => {
    const state = createInitialAppWizardState();
    expect(state.assayId).toBe(ASSAY_TYPE.TRANSFECTION);
    expect(state.intervalValue).toBe(10);
  });

  test("switching transfection -> killing replaces the gene-expression default with 5 minutes", () => {
    const { set, get } = drive(createInitialAppWizardState());

    appWizardActions.setAssayId(set, ASSAY_TYPE.KILLING_DEATH_REPORTER);

    expect(get().assayId).toBe(ASSAY_TYPE.KILLING_DEATH_REPORTER);
    expect(get().intervalValue).toBe(5);
  });

  test("switching transfection -> killing persists the killing default into assay.json", () => {
    const { set, get } = drive(createInitialAppWizardState());

    appWizardActions.setAssayId(set, ASSAY_TYPE.KILLING_DEATH_REPORTER);

    const json = buildAppAssayJsonFromWizard(get());
    expect(json.interval.value).toBe(5);
    expect(json.interval.unit).toBe("minute");
    expect(json.type).toBe(ASSAY_TYPE.KILLING_DEATH_REPORTER);
  });

  test("a user-entered interval survives switching assays", () => {
    const { set, get } = drive(createInitialAppWizardState());
    appWizardActions.patchWizard(set, { intervalValue: 7 });

    appWizardActions.setAssayId(set, ASSAY_TYPE.KILLING_DEATH_REPORTER);

    expect(get().assayId).toBe(ASSAY_TYPE.KILLING_DEATH_REPORTER);
    expect(get().intervalValue).toBe(7);

    const json = buildAppAssayJsonFromWizard(get());
    expect(json.interval.value).toBe(7);

    appWizardActions.setAssayId(set, ASSAY_TYPE.TRANSFECTION);
    expect(get().intervalValue).toBe(7);
    expect(buildAppAssayJsonFromWizard(get()).interval.value).toBe(7);
  });

  test("the transfection default of 10 is replaced by the killing default", () => {
    const { set, get } = drive(createInitialAppWizardState());
    appWizardActions.patchWizard(set, { intervalValue: 10 });

    appWizardActions.setAssayId(set, ASSAY_TYPE.KILLING_DEATH_REPORTER);

    expect(get().assayId).toBe(ASSAY_TYPE.KILLING_DEATH_REPORTER);
    expect(get().intervalValue).toBe(5);
  });

  test("switching transfection -> LNP binding replaces the gene-expression default with 1 minute", () => {
    const { set, get } = drive(createInitialAppWizardState());

    appWizardActions.setAssayId(set, ASSAY_TYPE.LNP_BINDING);

    expect(get().assayId).toBe(ASSAY_TYPE.LNP_BINDING);
    expect(get().intervalValue).toBe(1);
    expect(get().analysis?.minGradient).toBe(50);
    expect(get().analysis?.boxSize).toBe(7);
    expect(get().analysis?.skipSegment).toBeUndefined();

    const json = buildAppAssayJsonFromWizard(get());
    expect(json.type).toBe(ASSAY_TYPE.LNP_BINDING);
    expect(json.interval.value).toBe(1);
    expect(json.analysis?.minGradient).toBe(50);
    expect(json.analysis?.boxSize).toBe(7);
  });

  test("switching killing -> transfection replaces the killing default with 10 minutes", () => {
    const { set, get } = drive(createInitialAppWizardState());
    appWizardActions.setAssayId(set, ASSAY_TYPE.KILLING_DEATH_REPORTER);
    expect(get().intervalValue).toBe(5);

    appWizardActions.setAssayId(set, ASSAY_TYPE.TRANSFECTION);

    expect(get().assayId).toBe(ASSAY_TYPE.TRANSFECTION);
    expect(get().intervalValue).toBe(10);
  });

  test("a cleared interval survives writeAppSession -> readAppSession", () => {
    const { set, get } = drive(createInitialAppWizardState());

    appWizardActions.setAssayId(set, ASSAY_TYPE.KILLING_DEATH_REPORTER);
    appWizardActions.patchWizard(set, { intervalValue: null });
    expect(get().intervalValue).toBeNull();

    const restored = readAppSession();
    expect(restored).not.toBeNull();
    expect(restored?.assayId).toBe(ASSAY_TYPE.KILLING_DEATH_REPORTER);
    expect(restored?.intervalValue).toBeNull();
  });

  test("a session without positionIndexVersion stays legacy instead of becoming v1", () => {
    const storage = createMemoryStorage();
    configureLiscaStorage({ session: storage });
    storage.setItem(
      "lisca-session",
      JSON.stringify({
        state: {
          assayId: ASSAY_TYPE.TRANSFECTION,
          samples: [{ id: "sample:0", name: "A", positions: "138", segmentation: "", signal: "" }],
        },
      }),
    );

    const restored = readAppSession();
    expect(restored?.positionIndexVersion).toBeNull();
    expect(restored?.samples[0]?.positions).toBe("138");
  });
});

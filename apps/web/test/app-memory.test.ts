import { readAppWizardMemoryRecent } from "@lisca/client/app/wizard-memory";
import { configureLiscaStorage, type LiscaStorageAdapter } from "@lisca/utils";
import { beforeEach, describe, expect, it } from "vite-plus/test";

import { buildAppAssayJsonFromWizard, createInitialAppWizardState } from "../src/state/app-store";
import { recordAppAssayMemory } from "../src/utils/app-memory";

function createMemoryStorage(): LiscaStorageAdapter {
  const items = new Map<string, string>();
  return {
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => void items.set(key, value),
    removeItem: (key) => void items.delete(key),
  };
}

beforeEach(() => configureLiscaStorage({ local: createMemoryStorage() }));

describe("recordAppAssayMemory", () => {
  it("remembers the assay plus its workspace and source for the other pickers", () => {
    const assayJson = buildAppAssayJsonFromWizard({
      ...createInitialAppWizardState(),
      name: "TF84",
      dataSourceKind: "nd2",
      dataPath: "/data/TF84.nd2",
      workspacePath: "/data/TF84_portable",
    });
    recordAppAssayMemory("/data/TF84_portable/assay.json", assayJson);

    expect(readAppWizardMemoryRecent("assay").assays).toMatchObject([
      { path: "/data/TF84_portable/assay.json", assayLabel: "TF84" },
    ]);
    expect(readAppWizardMemoryRecent("workspace").workspaces).toEqual([
      { path: "/data/TF84_portable", label: "TF84" },
    ]);
    expect(readAppWizardMemoryRecent("source").sources).toMatchObject([
      { source: { kind: "nd2", path: "/data/TF84.nd2" } },
    ]);
  });
});

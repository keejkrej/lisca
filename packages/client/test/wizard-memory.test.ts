import { configureLiscaStorage, type LiscaStorageAdapter } from "@lisca/utils";
import { beforeEach, describe, expect, it } from "vite-plus/test";

import {
  forgetAppAssay,
  readAppWizardMemoryRecent,
  touchAppWizardMemory,
} from "../src/app/wizard-memory";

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

describe("app wizard memory", () => {
  let storage: LiscaStorageAdapter;

  beforeEach(() => {
    storage = createMemoryStorage();
    configureLiscaStorage({ local: storage });
  });

  it("records and returns recent workspaces", () => {
    touchAppWizardMemory({ kind: "workspace", path: "/data/run-a", label: "Run A" });
    touchAppWizardMemory({ kind: "workspace", path: "/data/run-b" });

    expect(readAppWizardMemoryRecent("workspace").workspaces).toEqual([
      { path: "/data/run-b", label: undefined },
      { path: "/data/run-a", label: "Run A" },
    ]);

    const stored = JSON.parse(storage.getItem("lisca.recentMemory") ?? "null") as {
      workspaces: Array<{ lastUsedAt: unknown }>;
    };
    expect(stored.workspaces[0]?.lastUsedAt).toEqual(expect.any(Number));
  });

  it("dedupes sources and assays by identity", () => {
    touchAppWizardMemory({
      kind: "source",
      source: { kind: "nd2", path: "/data/sample.nd2" },
      label: "first",
    });
    touchAppWizardMemory({
      kind: "source",
      source: { kind: "nd2", path: "/data/sample.nd2" },
      label: "again",
    });
    touchAppWizardMemory({
      kind: "assay",
      path: "/data/run/assay.json",
      assayLabel: "Gene expr",
      workspacePath: "/data/run",
    });
    touchAppWizardMemory({
      kind: "assay",
      path: "/data/run/assay.json",
      assayLabel: "Updated",
    });

    expect(readAppWizardMemoryRecent("source").sources).toEqual([
      {
        source: { kind: "nd2", path: "/data/sample.nd2" },
        label: "again",
      },
    ]);
    expect(readAppWizardMemoryRecent("assay").assays).toEqual([
      {
        path: "/data/run/assay.json",
        assayLabel: "Updated",
        workspacePath: undefined,
      },
    ]);
  });

  it("forgets one recent assay and leaves workspace memory", () => {
    touchAppWizardMemory({
      kind: "assay",
      path: "/data/a/assay.json",
      assayLabel: "A",
      workspacePath: "/data/a",
    });
    touchAppWizardMemory({
      kind: "assay",
      path: "/data/b/assay.json",
      assayLabel: "B",
    });
    touchAppWizardMemory({ kind: "workspace", path: "/data/a", label: "A" });

    forgetAppAssay("  /data/a/assay.json  ");

    expect(readAppWizardMemoryRecent("assay").assays).toEqual([
      {
        path: "/data/b/assay.json",
        assayLabel: "B",
        workspacePath: undefined,
      },
    ]);
    expect(readAppWizardMemoryRecent("workspace").workspaces).toEqual([
      { path: "/data/a", label: "A" },
    ]);

    forgetAppAssay("/data/missing/assay.json");
    forgetAppAssay("  ");
    expect(readAppWizardMemoryRecent("assay").assays).toEqual([
      {
        path: "/data/b/assay.json",
        assayLabel: "B",
        workspacePath: undefined,
      },
    ]);
  });
});

import { configureLiscaStorage, type LiscaStorageAdapter } from "@lisca/utils";
import { beforeEach, describe, expect, it } from "vite-plus/test";

import {
  forgetRecentSource,
  forgetRecentWorkspace,
  readRecentMemory,
  recentSourceByPath,
  recentSourcePickerItems,
  touchRecentMemory,
} from "../src/session/recent-memory";
import { writeWorkSessions } from "../src/session/work-session";
import { readAppWizardMemoryRecent } from "../src/app/wizard-memory";

function createMemoryStorage(): LiscaStorageAdapter {
  const items = new Map<string, string>();
  return {
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => void items.set(key, value),
    removeItem: (key) => void items.delete(key),
  };
}

const nd2 = { kind: "nd2" as const, path: "/data/run.nd2" };
const czi = { kind: "czi" as const, path: "/data/run.czi" };
const folder = {
  kind: "folder" as const,
  path: "/data/jb4_portable",
  subfolderTemplate: "{p}",
  filenameTemplate: "img_{t}.tif",
};

describe("recent memory", () => {
  let storage: LiscaStorageAdapter;
  beforeEach(() => {
    storage = createMemoryStorage();
    configureLiscaStorage({ local: storage });
  });

  it("keeps one recents list per picker, newest first", () => {
    touchRecentMemory("lisca", { kind: "workspace", path: "/ws/a" });
    touchRecentMemory("lisca", { kind: "workspace", path: "/ws/b" });
    touchRecentMemory("lisca", { kind: "source", source: nd2 });

    const memory = readRecentMemory("lisca");
    expect(memory.workspaces.map((entry) => entry.path)).toEqual(["/ws/b", "/ws/a"]);
    expect(memory.sources.map((entry) => entry.source)).toEqual([nd2]);
    expect(memory.assays).toEqual([]);
  });

  it("keeps a label when the same workspace is touched again without one", () => {
    touchRecentMemory("lisca", { kind: "workspace", path: "/ws/a", label: "Run A" });
    touchRecentMemory("lisca", { kind: "workspace", path: "/ws/a" });
    expect(readRecentMemory("lisca").workspaces).toMatchObject([{ path: "/ws/a", label: "Run A" }]);
  });

  it("writes the app's storage key", () => {
    touchRecentMemory("lisca", { kind: "workspace", path: "/ws/s", label: "TF84" });
    expect(storage.getItem("lisca.recentMemory")).toContain("/ws/s");
    expect(readAppWizardMemoryRecent("workspace").workspaces).toEqual([
      { path: "/ws/s", label: "TF84" },
    ]);
  });

  it("lists recent sources for the picker that matches their kind", () => {
    const sources = [
      { source: folder, label: "JB4" },
      { source: nd2 },
      { source: czi, label: "Run" },
    ];
    expect(recentSourcePickerItems(sources, "folder")).toEqual([
      { path: "/data/jb4_portable", label: "JB4" },
    ]);
    expect(recentSourcePickerItems(sources, "nd2_file")).toEqual([{ path: "/data/run.nd2" }]);
    expect(recentSourcePickerItems(sources, "czi_file")).toEqual([
      { path: "/data/run.czi", label: "Run" },
    ]);
    expect(recentSourcePickerItems(sources, "workspace")).toEqual([]);
    expect(recentSourceByPath(sources, "folder", "/data/jb4_portable")).toEqual(folder);
    expect(recentSourceByPath(sources, "nd2_file", "/data/jb4_portable")).toBeUndefined();
  });

  it("seeds recents from the saved work sessions", () => {
    writeWorkSessions("lisca", [
      { id: "1", workspacePath: "/ws/old", source: nd2, lastOpenedAt: "2026-01-01T00:00:00Z" },
      {
        id: "2",
        workspacePath: "/ws/new",
        source: czi,
        label: "New",
        lastOpenedAt: "2026-02-01T00:00:00Z",
      },
    ]);
    const seeded = readRecentMemory("lisca");
    expect(seeded.workspaces.map((entry) => entry.path)).toEqual(["/ws/new", "/ws/old"]);
    expect(seeded.sources.map((entry) => entry.source)).toEqual([czi, nd2]);

    touchRecentMemory("lisca", { kind: "workspace", path: "/ws/newest" });
    expect(readRecentMemory("lisca").workspaces.map((entry) => entry.path)).toEqual([
      "/ws/newest",
      "/ws/new",
      "/ws/old",
    ]);
  });

  it("forgets recent workspaces and sources by picker mode", () => {
    touchRecentMemory("lisca", { kind: "workspace", path: "/ws/a" });
    touchRecentMemory("lisca", { kind: "workspace", path: "/ws/b" });
    touchRecentMemory("lisca", { kind: "source", source: nd2 });
    touchRecentMemory("lisca", { kind: "source", source: czi });

    forgetRecentWorkspace("lisca", "/ws/a");
    expect(readRecentMemory("lisca").workspaces.map((entry) => entry.path)).toEqual(["/ws/b"]);

    // Wrong mode leaves the ND2 entry intact.
    forgetRecentSource("lisca", "czi_file", "/data/run.nd2");
    expect(readRecentMemory("lisca").sources.map((entry) => entry.source)).toEqual([czi, nd2]);

    forgetRecentSource("lisca", "nd2_file", "/data/run.nd2");
    expect(readRecentMemory("lisca").sources.map((entry) => entry.source)).toEqual([czi]);
  });
});

import { configureLiscaStorage, liscaLocalStorage, type LiscaStorageAdapter } from "@lisca/utils";
import { beforeEach, describe, expect, it, vi } from "vite-plus/test";

import {
  isValidWorkSession,
  readWorkSessions,
  appAssayJsonPathForSaveTo,
  touchAlignWorkSessionFromState,
  touchAppWorkSessionFromAssayPath,
  touchWorkSession,
} from "../src/session/work-session";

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

describe("work-session registry", () => {
  beforeEach(() => {
    configureLiscaStorage({
      local: createMemoryStorage(),
      session: createMemoryStorage(),
    });
    vi.stubGlobal("crypto", {
      randomUUID: () => "session-id-1",
    });
  });

  it("needs at least a workspace or an assay.json path", () => {
    expect(touchWorkSession("lisca", {})).toBeNull();
    expect(readWorkSessions("lisca")).toHaveLength(0);

    touchWorkSession("lisca", { workspacePath: "/data/ws-a" });
    expect(readWorkSessions("lisca")).toHaveLength(1);
  });

  it("stores the assay.json path as the app session identity", () => {
    touchAppWorkSessionFromAssayPath("/data/run/assay.json", "Gene expr");
    const sessions = readWorkSessions("lisca");
    expect(sessions).toHaveLength(1);
    expect(sessions[0]?.assayJsonPath).toBe("/data/run/assay.json");
    expect(sessions[0]?.label).toBe("Gene expr");
  });

  it("touchAlignWorkSessionFromState ignores incomplete state", () => {
    touchAlignWorkSessionFromState({
      workspacePath: "/data/ws-a",
      source: null,
    });
    expect(readWorkSessions("lisca")).toHaveLength(0);
  });

  it("appAssayJsonPathForSaveTo appends assay.json", () => {
    expect(appAssayJsonPathForSaveTo("/data/run/")).toBe("/data/run/assay.json");
  });

  it("ignores the legacy server field on stored sessions and dedupes by path", () => {
    // Sessions saved before the server-identity removal still carry a `server` field.
    liscaLocalStorage().setItem(
      "lisca.workSessions",
      JSON.stringify([
        {
          id: "a",
          server: "http://remote:8767",
          assayJsonPath: "/run-a/assay.json",
          lastOpenedAt: "2026-06-15T10:00:00.000Z",
        },
        {
          id: "b",
          server: "local",
          assayJsonPath: "/run-b/assay.json",
          lastOpenedAt: "2026-06-15T09:00:00.000Z",
        },
      ]),
    );
    expect(readWorkSessions("lisca").map((session) => session.id)).toEqual(["a", "b"]);

    touchAppWorkSessionFromAssayPath("/run-b/assay.json");
    const sessions = readWorkSessions("lisca");
    expect(sessions.map((session) => session.assayJsonPath)).toEqual([
      "/run-b/assay.json",
      "/run-a/assay.json",
    ]);
    expect(sessions[0]).not.toHaveProperty("server");
    expect(isValidWorkSession("lisca", sessions[0]!)).toBe(true);
  });
});

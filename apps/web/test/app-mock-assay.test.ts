import { Router, View } from "@effect/ui";
import { createInitialAlignUiState, createAppPersist } from "@lisca/client/atoms/align-ui";
import { APP_ALIGN_SESSION_KEY } from "@lisca/client/atoms/align-ui-app";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";

import { resetAppRegistry, appRegistry } from "../src/state/app-registry";
import { cleanupMounted, mountAppShellTest, waitForCondition } from "./render-helper";

const mocks = vi.hoisted(() => ({
  assayPath: null as string | null,
  readTextFile: vi.fn(),
  resumeAppPendingRuns: vi.fn(async (_options: { workspacePath: string }) => () => {}),
}));

vi.mock("../src/api/app-mock", () => ({
  appMockAssayPath: () => mocks.assayPath,
}));
vi.mock("../src/api/app-port", async (importOriginal) => {
  const actual = (await importOriginal()) as typeof import("../src/api/app-port");
  return {
    ...actual,
    appClient: { ...actual.appClient, readTextFile: mocks.readTextFile },
  };
});
vi.mock("@lisca/client/session/resume-pending-runs", () => ({
  resumeAppPendingRuns: mocks.resumeAppPendingRuns,
}));

import { AppWorkSessionGate } from "../src/components/app-work-session-gate";
import {
  buildAppAssayJsonFromWizard,
  createInitialAppWizardState,
  appWizardAtom,
} from "../src/state/app-store";

const assayJson = buildAppAssayJsonFromWizard({
  ...createInitialAppWizardState(),
  name: "Fixture",
  dataSourceKind: "nd2",
  dataPath: "/data/fixture.nd2",
  workspacePath: "/data/fixture-workspace",
});

const savedSource = {
  kind: "folder" as const,
  path: "/data/saved-source",
  subfolderTemplate: "Pos{pos}",
  filenameTemplate: "img.tif",
};

beforeEach(() => {
  resetAppRegistry();
});

afterEach(async () => {
  await cleanupMounted();
  mocks.assayPath = null;
  sessionStorage.clear();
  window.location.hash = "";
  vi.clearAllMocks();
  resetAppRegistry();
});

async function mountGate(probe: () => Promise<unknown> = () => Promise.resolve("ok")) {
  const history = Router.memoryHistory("/assay");
  await mountAppShellTest((h) => AppWorkSessionGate(h, { children: View.text("") }), {
    probe,
    history,
  });
  return {
    history,
    wizardName: () => appRegistry.get(appWizardAtom).name,
  };
}

describe("App browser mock", () => {
  it("does not open an assay when mock mode is off", async () => {
    mocks.assayPath = null;
    await mountGate();
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(mocks.readTextFile).not.toHaveBeenCalled();
  });

  it("opens the fixture assay once the server answers and ignores a saved workspace", async () => {
    createAppPersist(APP_ALIGN_SESSION_KEY).write({
      ...createInitialAlignUiState(),
      workspacePath: "/data/saved-workspace",
      source: savedSource,
    });
    mocks.assayPath = "/data/fixture-workspace/assay.json";
    mocks.readTextFile.mockImplementation(() => Effect.succeed(JSON.stringify(assayJson)));
    const { history, wizardName } = await mountGate();

    await waitForCondition(() => mocks.readTextFile.mock.calls.length === 1);
    expect(mocks.readTextFile).toHaveBeenCalledWith("/data/fixture-workspace/assay.json");
    await waitForCondition(
      () => wizardName() === "Fixture" && history.current().url === "/metadata",
    );
    expect(history.current().url).toBe("/metadata");
    expect(mocks.resumeAppPendingRuns.mock.calls.map((call) => call[0]?.workspacePath)).toEqual([
      "/data/fixture-workspace",
    ]);
  });

  it("retries a failed read and then opens Metadata", async () => {
    mocks.assayPath = "/data/fixture-workspace/assay.json";
    let reads = 0;
    mocks.readTextFile.mockImplementation(() => {
      reads += 1;
      if (reads === 1) return Effect.fail(new Error("server down"));
      return Effect.succeed(JSON.stringify(assayJson));
    });
    const { history, wizardName } = await mountGate(() => Promise.reject(new Error("down")));

    await waitForCondition(
      () => wizardName() === "Fixture" && history.current().url === "/metadata",
      4_000,
    );
    expect(history.current().url).toBe("/metadata");
    expect(reads).toBeGreaterThanOrEqual(2);
  });
});

import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";

const mocks = vi.hoisted(() => ({
  readTextFile: vi.fn(),
  resumeAppPendingRuns: vi.fn(async (_options: { workspacePath: string }) => () => {}),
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
import { resetAppRegistry, appRegistry } from "../src/state/app-registry";
import { getActiveAppSession } from "../src/state/app-session-context";
import {
  buildAppAssayJsonFromWizard,
  createInitialAppWizardState,
  appWizardAtom,
} from "../src/state/app-store";
import { cleanupMounted, mountAppShellTest, waitForCondition } from "./render-helper";

const assayJson = buildAppAssayJsonFromWizard({
  ...createInitialAppWizardState(),
  name: "TF84",
  dataSourceKind: "nd2",
  dataPath: "/data/TF84.nd2",
  workspacePath: "/data/TF84_portable",
});

beforeEach(() => {
  resetAppRegistry();
});

afterEach(async () => {
  await cleanupMounted();
  vi.clearAllMocks();
});

describe("Open through the App session gate", () => {
  it("loads the assay and reattaches runs in its workspace", async () => {
    mocks.readTextFile.mockImplementation(() => Effect.succeed(JSON.stringify(assayJson)));

    await mountAppShellTest((h) =>
      AppWorkSessionGate(h, {
        key: "session-gate",
        children: h.div.children("lisca"),
      }),
    );

    const session = await waitForCondition(() => {
      try {
        return getActiveAppSession();
      } catch {
        return null;
      }
    });

    const loaded = await session.openAssay("/data/TF84_portable/assay.json");
    expect(loaded.name).toBe("TF84");
    expect(appRegistry.get(appWizardAtom).name).toBe("TF84");
    await waitForCondition(() => mocks.resumeAppPendingRuns.mock.calls.length === 1);
    expect(mocks.resumeAppPendingRuns.mock.calls[0]![0]).toMatchObject({
      workspacePath: "/data/TF84_portable",
    });
  });
});

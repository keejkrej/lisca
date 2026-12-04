import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";

import { resetAppRegistry, appRegistry } from "../src/state/app-registry";
import { appAlignUiAtom } from "../src/state/app-align-store";
import { createAppAlignController } from "../src/state/use-app-align-state";

beforeEach(() => {
  resetAppRegistry();
});

afterEach(() => {
  resetAppRegistry();
});

describe("createAppAlignController", () => {
  it("computes getState() and assayDefaultTime without infinite recursion", () => {
    const controller = createAppAlignController({ onNavigate: () => {} });
    try {
      const initial = controller.getState();
      expect(initial.assayDefaultTime).toBe(0);

      const currentUi = appRegistry.get(appAlignUiAtom);
      appRegistry.set(appAlignUiAtom, {
        ...currentUi,
        scan: {
          positions: [1],
          channels: [0],
          times: [5, 10, 15],
          zSlices: [0],
        },
      });

      const withScan = controller.getState();
      expect(withScan.assayDefaultTime).toBe(15);
    } finally {
      controller.dispose();
    }
  });
});

import { afterEach, beforeEach, describe, expect, it } from "vite-plus/test";

import { resetStudioRegistry, studioRegistry } from "../src/state/studio-registry";
import { studioAlignUiAtom } from "../src/state/studio-align-store";
import { createStudioAlignController } from "../src/state/use-studio-align-state";

beforeEach(() => {
  resetStudioRegistry();
});

afterEach(() => {
  resetStudioRegistry();
});

describe("createStudioAlignController", () => {
  it("computes getState() and assayDefaultTime without infinite recursion", () => {
    const controller = createStudioAlignController({ onNavigate: () => {} });
    try {
      const initial = controller.getState();
      expect(initial.assayDefaultTime).toBe(0);

      const currentUi = studioRegistry.get(studioAlignUiAtom);
      studioRegistry.set(studioAlignUiAtom, {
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

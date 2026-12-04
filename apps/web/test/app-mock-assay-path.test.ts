import { describe, expect, it } from "vite-plus/test";

import { appMockAssayPath } from "../src/api/app-mock";

describe("appMockAssayPath", () => {
  it("returns null unless mock mode names an assay", () => {
    expect(appMockAssayPath({})).toBeNull();
    expect(appMockAssayPath({ VITE_LISCA_MOCK: "1" })).toBeNull();
    expect(appMockAssayPath({ VITE_LISCA_MOCK: "1", VITE_LISCA_MOCK_ASSAY: "  " })).toBeNull();
    expect(appMockAssayPath({ VITE_LISCA_MOCK_ASSAY: "/ws/assay.json" })).toBeNull();
  });

  it("returns the trimmed assay path in mock mode", () => {
    expect(
      appMockAssayPath({ VITE_LISCA_MOCK: "1", VITE_LISCA_MOCK_ASSAY: " /ws/assay.json " }),
    ).toBe("/ws/assay.json");
  });
});

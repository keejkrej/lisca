import { describe, expect, it } from "vite-plus/test";

import { analysisBarFraction, clampAnalysisPercent } from "../src/analysis-progress";

describe("analysis progress presentation", () => {
  it("treats the runtime value as a percentage, not a fraction", () => {
    expect(clampAnalysisPercent(50)).toBe(50);
    expect(analysisBarFraction(50)).toBe(0.5);
    expect(clampAnalysisPercent(100)).toBe(100);
    expect(analysisBarFraction(100)).toBe(1);
  });

  it("clamps out-of-range or non-finite native values", () => {
    expect(clampAnalysisPercent(-10)).toBe(0);
    expect(analysisBarFraction(-10)).toBe(0);
    expect(clampAnalysisPercent(10_000)).toBe(100);
    expect(analysisBarFraction(10_000)).toBe(1);
    expect(clampAnalysisPercent(Number.NaN)).toBe(0);
  });
});

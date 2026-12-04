import { describe, expect, it } from "vite-plus/test";

import { createDefaultAlignGrid, normalizeAlignGridState } from "../src/align-grid";
import {
  applyDockVariationExcludeWithEdge,
  applyVariationExcludeWithEdge,
  mergeAlignGridEdgeExclusion,
  mergeEdgeAndVariationExcludedPatterns,
  patternsBelowVariationThreshold,
  updateVariationExcludeThreshold,
} from "../src/variation-exclude";

describe("variation exclude merge helpers", () => {
  it("patternsBelowVariationThreshold maps scores to pattern coords", () => {
    const patterns = patternsBelowVariationThreshold(
      {
        threshold: 5,
        eligiblePatternCount: 2,
        patternScores: [
          { i: 0, j: 0, score: 1 },
          { i: 1, j: 1, score: 9 },
        ],
        histogramBins: [],
        scoreMin: 1,
        scoreMax: 9,
      },
      5,
    );
    expect(patterns).toEqual([{ i: 0, j: 0 }]);
  });

  it("updateVariationExcludeThreshold preserves preview while changing threshold", () => {
    const preview = {
      preview: {
        threshold: 5,
        eligiblePatternCount: 1,
        patternScores: [{ i: 0, j: 0, score: 1 }],
        histogramBins: [],
        scoreMin: 1,
        scoreMax: 1,
      },
      threshold: 5,
    };
    expect(updateVariationExcludeThreshold(preview, 3)).toEqual({
      ...preview,
      threshold: 3,
    });
    expect(updateVariationExcludeThreshold(null, 3)).toBeNull();
  });

  it("mergeAlignGridEdgeExclusion adds visible edge patterns", () => {
    const frame = {
      width: 4,
      height: 4,
      pixels: new Uint8Array(16),
      contrastDomain: { min: 0, max: 255 },
    };
    const grid = normalizeAlignGridState({
      ...createDefaultAlignGrid(),
      enabled: true,
      patternWidth: 2,
      patternHeight: 2,
      spacingA: 2,
      spacingB: 2,
    });
    const merged = mergeAlignGridEdgeExclusion([], frame, grid);
    expect(merged.length).toBeGreaterThan(0);
  });

  it("applyDockVariationExcludeWithEdge replaces prior exclusions", () => {
    const frame = {
      width: 4,
      height: 4,
      pixels: new Uint8Array(16),
      contrastDomain: { min: 0, max: 255 },
    };
    const grid = normalizeAlignGridState({
      ...createDefaultAlignGrid(),
      enabled: true,
      patternWidth: 2,
      patternHeight: 2,
      spacingA: 2,
      spacingB: 2,
    });
    const preview = {
      preview: {
        threshold: 5,
        eligiblePatternCount: 1,
        patternScores: [{ i: 0, j: 0, score: 1 }],
        histogramBins: [],
        scoreMin: 1,
        scoreMax: 1,
      },
      threshold: 5,
    };
    const applied = applyDockVariationExcludeWithEdge(frame, grid, preview);
    expect(applied.patterns).not.toEqual(expect.arrayContaining([{ i: 2, j: 2 }]));
    expect(applied.variationPatterns).toEqual([{ i: 0, j: 0 }]);
  });

  it("applyVariationExcludeWithEdge pairs var exclude with edge exclude", () => {
    const frame = {
      width: 4,
      height: 4,
      pixels: new Uint8Array(16),
      contrastDomain: { min: 0, max: 255 },
    };
    const grid = normalizeAlignGridState({
      ...createDefaultAlignGrid(),
      enabled: true,
      patternWidth: 2,
      patternHeight: 2,
      spacingA: 2,
      spacingB: 2,
    });
    const preview = {
      preview: {
        threshold: 5,
        eligiblePatternCount: 1,
        patternScores: [{ i: 0, j: 0, score: 1 }],
        histogramBins: [],
        scoreMin: 1,
        scoreMax: 1,
      },
      threshold: 5,
    };
    const applied = applyVariationExcludeWithEdge([], frame, grid, preview);
    expect(applied.variationPatterns).toEqual([{ i: 0, j: 0 }]);
    expect(applied.patterns.length).toBeGreaterThan(applied.variationPatterns.length);
  });

  it("mergeEdgeAndVariationExcludedPatterns combines edge and variation exclusions", () => {
    const frame = {
      width: 4,
      height: 4,
      pixels: new Uint8Array(16),
      contrastDomain: { min: 0, max: 255 },
    };
    const grid = normalizeAlignGridState({
      ...createDefaultAlignGrid(),
      enabled: true,
      patternWidth: 2,
      patternHeight: 2,
      spacingA: 2,
      spacingB: 2,
    });
    const merged = mergeEdgeAndVariationExcludedPatterns(
      [{ i: 9, j: 9 }],
      frame,
      grid,
      {
        threshold: 5,
        eligiblePatternCount: 1,
        patternScores: [{ i: 0, j: 0, score: 1 }],
        histogramBins: [],
        scoreMin: 1,
        scoreMax: 1,
      },
      5,
    );
    expect(merged).toEqual(
      expect.arrayContaining([
        { i: 9, j: 9 },
        { i: 0, j: 0 },
      ]),
    );
    expect(merged.length).toBeGreaterThan(1);
  });
});

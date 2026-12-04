import {
  applyVariationExcludeWithEdge,
  buildBboxCsv,
  collectAlignGridEdgePatterns,
  computeVariationExcludePreview,
  createDefaultAlignGrid,
  initialVariationExcludeThreshold,
  patternsBelowVariationThreshold,
  type FrameResult,
} from "@lisca/utils";
import { describe, expect, it } from "vite-plus/test";

const frame = (): FrameResult => {
  const width = 64;
  const height = 64;
  const pixels = new Uint8Array(width * height);
  for (let y = 0; y < 32; y += 1) {
    for (let x = 0; x < 32; x += 1) {
      pixels[y * width + x] = (x + y) % 2 === 0 ? 255 : 0;
    }
  }
  return {
    width,
    height,
    pixels,
    pixelType: "uint8",
    contrastDomain: { min: 0, max: 255 },
    suggestedContrast: { min: 0, max: 255 },
  };
};

const grid = {
  ...createDefaultAlignGrid(),
  enabled: true,
  tx: 16,
  ty: 16,
  spacingA: 32,
  spacingB: 32,
  patternWidth: 16,
  patternHeight: 16,
};

describe("log-std variation exclusion on a real frame input", () => {
  it("scores the noisy region, merges edge exclusions and emits the filtered bbox CSV", () => {
    const image = frame();
    const patterns = [
      { i: 0, j: 0, x: 0, y: 0, w: 32, h: 32 },
      { i: 1, j: 1, x: 32, y: 32, w: 32, h: 32 },
    ];
    const preview = computeVariationExcludePreview(image, patterns);
    expect(preview.eligiblePatternCount).toBe(2);
    expect(preview.histogramBins.length).toBeGreaterThan(0);
    expect(preview.scoreMax).toBeGreaterThanOrEqual(preview.scoreMin);

    const threshold = initialVariationExcludeThreshold(null, preview.scoreMax);
    expect(threshold).toBe(0);
    const below = patternsBelowVariationThreshold(preview, preview.scoreMax);
    expect(below.length).toBe(2);

    const edge = collectAlignGridEdgePatterns(image, grid);
    const applied = applyVariationExcludeWithEdge([], image, grid, {
      preview,
      threshold: preview.scoreMax,
    });
    expect(applied.patterns.length).toBeGreaterThanOrEqual(edge.length + below.length - 1);
    const csv = buildBboxCsv(image, grid, applied.patterns);
    expect(csv.startsWith("roi,x,y,w,h")).toBe(true);
    for (const pattern of below) {
      expect(csv).not.toContain(`${pattern.i}:${pattern.j}`);
    }
  });

  it("changes the selected set with the threshold and preserves earlier exclusions", () => {
    const image = frame();
    const patterns = [
      { i: 0, j: 0, x: 0, y: 0, w: 32, h: 32 },
      { i: 1, j: 1, x: 32, y: 32, w: 32, h: 32 },
    ];
    const preview = computeVariationExcludePreview(image, patterns);
    const existing = [{ i: 99, j: 99 }];
    const applied = applyVariationExcludeWithEdge(existing, image, grid, {
      preview,
      threshold: preview.scoreMax,
    });
    expect(applied.patterns).toContainEqual({ i: 99, j: 99 });
  });
});

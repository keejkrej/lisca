import { describe, expect, it } from "vite-plus/test";

import { applyBinaryMask, applySmartSegmentMask, maskMaxValue } from "../src/smart-mask";

describe("smart segment mask application", () => {
  it("only clears and repaints the active class", () => {
    const mask = new Uint8Array([1, 1, 2, 3, 0]);
    const binary = new Uint8Array([0, 1, 1, 0, 0]);
    const next = applySmartSegmentMask(mask, binary, 1);
    expect(Array.from(next)).toEqual([0, 1, 1, 3, 0]);
    // The source mask is not mutated (undo keeps the previous bytes).
    expect(Array.from(mask)).toEqual([1, 1, 2, 3, 0]);
    expect(Array.from(applyBinaryMask(mask, binary, 2))).toEqual([1, 2, 2, 3, 0]);
  });

  it("handles a 1e6-pixel mask without an argument-spread overflow", () => {
    const width = 1_000;
    const height = 1_000;
    const mask = new Uint8Array(width * height);
    mask[0] = 2;
    mask[width * height - 1] = 3;
    const binary = new Uint8Array(width * height);
    binary[1] = 1;
    binary[2] = 1;
    expect(maskMaxValue(mask)).toBe(3);
    const next = applySmartSegmentMask(mask, binary, 1);
    expect(next.length).toBe(width * height);
    expect(next[0]).toBe(2);
    expect(next[1]).toBe(1);
    expect(next[2]).toBe(1);
    expect(next[width * height - 1]).toBe(3);
  });

  it("reads the maximum class iteratively", () => {
    expect(maskMaxValue(new Uint8Array())).toBe(0);
    expect(maskMaxValue(new Uint8Array([0, 4, 2, 9, 1]))).toBe(9);
  });
});

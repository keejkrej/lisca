import { describe, expect, it } from "vite-plus/test";

import { commitSmartMask } from "../src/fullstack/smart-mask";

const labels = [{ id: "a" }, { id: "b" }, { id: "c" }];

describe("commitSmartMask", () => {
  it("preserves other classes, changes only the active class, and keeps undo history", () => {
    const currentMask = new Uint8Array([1, 1, 2, 3]);
    const history = [new Uint8Array([0, 0, 0, 0])];
    const committed = commitSmartMask({
      currentMask,
      history,
      labels,
      activeLabelId: "a",
      width: 2,
      height: 2,
      binary: new Uint8Array([0, 1, 1, 0]),
    });
    expect(committed.ok).toBe(true);
    if (!committed.ok) return;
    // Pixel 0 was active class 1 but is no longer predicted: cleared.
    // Pixels 1 and 2 are predicted foreground: active class 1.
    // Pixel 3 was class 3 and is untouched: preserved.
    expect(Array.from(committed.mask)).toEqual([0, 1, 1, 3]);
    // Undo restores the exact pre-smart mask, including classes 2 and 3.
    expect(Array.from(committed.history.at(-1)!)).toEqual([1, 1, 2, 3]);
    expect(Array.from(currentMask)).toEqual([1, 1, 2, 3]);
  });

  it("uses the selected active class value rather than always class 1", () => {
    const committed = commitSmartMask({
      currentMask: new Uint8Array([2, 2, 0, 0]),
      history: [],
      labels,
      activeLabelId: "b",
      width: 2,
      height: 2,
      binary: new Uint8Array([0, 1, 1, 0]),
    });
    expect(committed.ok).toBe(true);
    if (!committed.ok) return;
    expect(Array.from(committed.mask)).toEqual([0, 2, 2, 0]);
  });

  it("applies a 1e6-pixel result without a spread overflow", () => {
    const width = 1_000;
    const height = 1_000;
    const currentMask = new Uint8Array(width * height);
    currentMask[0] = 3;
    const binary = new Uint8Array(width * height);
    binary[1] = 1;
    const committed = commitSmartMask({
      currentMask,
      history: [],
      labels,
      activeLabelId: "a",
      width,
      height,
      binary,
    });
    expect(committed.ok).toBe(true);
    if (!committed.ok) return;
    expect(committed.mask.length).toBe(width * height);
    expect(committed.mask[0]).toBe(3);
    expect(committed.mask[1]).toBe(1);
    expect(committed.mask[width * height - 1]).toBe(0);
  });

  it("rejects a non-binary kernel plane and a missing label", () => {
    const rejectedClass = commitSmartMask({
      currentMask: new Uint8Array(4),
      history: [],
      labels,
      activeLabelId: "a",
      width: 2,
      height: 2,
      binary: new Uint8Array([0, 2, 0, 0]),
    });
    expect(rejectedClass.ok).toBe(false);
    const rejectedLabel = commitSmartMask({
      currentMask: new Uint8Array(4),
      history: [],
      labels,
      activeLabelId: null,
      width: 2,
      height: 2,
      binary: new Uint8Array(4),
    });
    expect(rejectedLabel.ok).toBe(false);
  });
});

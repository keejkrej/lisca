import { describe, expect, it } from "vite-plus/test";

import {
  EMPTY_EXCLUDED_ROIS,
  filterExcludedTraceRows,
  isRoiExcluded,
  isSharedYPlot,
  parseExcludedRois,
  serializeExcludedRois,
  withRoiExcluded,
  withRoiIncluded,
} from "../../src/shared/excluded-rois";

describe("excluded ROIs", () => {
  it("round-trips through JSON and drops malformed entries", () => {
    const doc = withRoiExcluded(EMPTY_EXCLUDED_ROIS, {
      sample: "A",
      pos: 3,
      roi: 7,
      reason: "double cell",
    });
    const parsed = parseExcludedRois(JSON.parse(serializeExcludedRois(doc)));
    expect(parsed).toEqual(doc);
    expect(
      parseExcludedRois({
        version: 1,
        excluded: [
          { sample: "A", pos: -1, roi: 7 },
          { sample: "A", pos: 3, roi: 7 },
          { sample: "A", pos: 3, roi: 7 },
        ],
      }),
    ).toEqual({ version: 1, excluded: [{ sample: "A", pos: 3, roi: 7 }] });
    expect(parseExcludedRois("nope")).toEqual(EMPTY_EXCLUDED_ROIS);
  });

  it("toggles exclusion by sample+pos+roi identity", () => {
    const doc = withRoiExcluded(EMPTY_EXCLUDED_ROIS, { sample: "A", pos: 3, roi: 7 });
    expect(isRoiExcluded(doc, { sample: "A", pos: 3, roi: 7 })).toBe(true);
    expect(isRoiExcluded(doc, { sample: "B", pos: 3, roi: 7 })).toBe(false);
    expect(withRoiIncluded(doc, { sample: "A", pos: 3, roi: 7 })).toEqual(EMPTY_EXCLUDED_ROIS);
  });

  it("filters trace rows for excluded ROIs only", () => {
    const doc = withRoiExcluded(EMPTY_EXCLUDED_ROIS, { sample: "A", pos: 3, roi: 7 });
    const rows = [
      { sample: "A", pos: 3, roi: 7, corrected: 1 },
      { sample: "A", pos: 3, roi: 8, corrected: 2 },
      { sample: "B", pos: 3, roi: 7, corrected: 3 },
    ];
    expect(filterExcludedTraceRows(rows, doc).map((row) => row.corrected)).toEqual([2, 3]);
    expect(filterExcludedTraceRows(rows, EMPTY_EXCLUDED_ROIS)).toHaveLength(3);
  });

  it("recognises shared-y plot files", () => {
    expect(isSharedYPlot("traces_shared_y.png")).toBe(true);
    expect(isSharedYPlot("traces.png")).toBe(false);
  });
});

import { ASSAY_TYPE, type AppAssaySampleRow } from "@lisca/contracts/assay";
import { describe, expect, it } from "vite-plus/test";

import {
  duplicateSampleNames,
  validateAssayForAnalysis,
  validAssayIdentity,
  validAssaySamples,
} from "../src/app/assay-validation";

const initial = {
  name: "",
  dataPath: "",
  workspacePath: "",
  intervalValue: 10,
  intervalUnit: "minute" as const,
  samples: [
    { id: "sample:0", name: "", positions: "", segmentation: "", signal: "" },
    { id: "sample:1", name: "", positions: "", segmentation: "", signal: "" },
  ],
  segmentationChannel: "",
  signalChannel: "",
};

describe("assay validation", () => {
  it("validates identity fields", () => {
    expect(
      validAssayIdentity({
        name: initial.name,
        dataPath: initial.dataPath,
        workspacePath: initial.workspacePath,
      }),
    ).toBe(false);
    expect(
      validAssayIdentity({
        name: "Run A",
        dataPath: "/data",
        workspacePath: "/save",
      }),
    ).toBe(true);
  });

  it("validates sample rows", () => {
    const samples = initial.samples.map((row, index) =>
      Object.assign({}, row, {
        name: row.name || `sample-${index}`,
        positions: "1:4",
        segmentation: row.segmentation || "0",
        signal: row.signal || "1",
      }),
    );
    expect(validAssaySamples(samples, { segmentation: "0", signal: "1" })).toBe(true);
  });

  it("reports missing assay and incomplete steps", () => {
    const result = validateAssayForAnalysis({
      assayId: null,
      name: initial.name,
      dataPath: initial.dataPath,
      workspacePath: initial.workspacePath,
      intervalValue: initial.intervalValue,
      intervalUnit: initial.intervalUnit,
      samples: initial.samples,
      segmentationChannel: initial.segmentationChannel,
      signalChannel: initial.signalChannel,
    });
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.errors[0]).toContain("Choose an assay type");
      expect(result.errors).toContain("Complete the Metadata step (name, source, workspace).");
    }
  });

  it("accepts a complete wizard snapshot", () => {
    const samples = initial.samples.map((row, index) =>
      Object.assign({}, row, {
        name: row.name || `sample-${index}`,
        positions: "1:4",
        segmentation: row.segmentation || "0",
        signal: row.signal || "1",
      }),
    );
    const result = validateAssayForAnalysis({
      assayId: ASSAY_TYPE.TRANSFECTION,
      name: "Run A",
      dataPath: "/data",
      workspacePath: "/save",
      intervalValue: 5,
      intervalUnit: "minute",
      samples,
      segmentationChannel: "0",
      signalChannel: "1",
    });
    expect(result.ok).toBe(true);
  });

  it("reports blank sample names", () => {
    const result = validateAssayForAnalysis({
      assayId: ASSAY_TYPE.TRANSFECTION,
      name: "Run A",
      dataPath: "/data",
      workspacePath: "/save",
      intervalValue: 5,
      intervalUnit: "minute",
      samples: [sampleRow("sample:0", "Control"), sampleRow("sample:1", "   ")],
      segmentationChannel: "0",
      signalChannel: "1",
    });
    expect(result).toEqual({
      ok: false,
      errors: ["Sample row 2: sample name must be non-empty."],
    });
    expect(
      validAssaySamples([sampleRow("sample:0", "   ")], { segmentation: "0", signal: "1" }),
    ).toBe(false);
  });

  it("reports duplicate sample names compared after trimming", () => {
    const samples = [
      sampleRow("sample:0", "Control"),
      sampleRow("sample:1", " Control "),
      sampleRow("sample:2", "Treated"),
    ];
    expect(duplicateSampleNames(samples)).toEqual(["Control"]);
    expect(validAssaySamples(samples, { segmentation: "0", signal: "1" })).toBe(false);
    const result = validateAssayForAnalysis({
      assayId: ASSAY_TYPE.TRANSFECTION,
      name: "Run A",
      dataPath: "/data",
      workspacePath: "/save",
      intervalValue: 5,
      intervalUnit: "minute",
      samples,
      segmentationChannel: "0",
      signalChannel: "1",
    });
    expect(result).toEqual({
      ok: false,
      errors: ['Sample name "Control" is used by more than one sample; names must be unique.'],
    });
  });
});

function sampleRow(id: string, name: string): AppAssaySampleRow {
  return { id, name, positions: "0:1", segmentation: "0", signal: "1" };
}

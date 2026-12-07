import { ASSAY_TYPE, POSITION_INDEX_VERSION, type AppAssaySampleRow } from "@lisca/contracts/assay";
import { describe, expect, test } from "vite-plus/test";

import { buildAppAssayJson, parseAppAssayJson } from "../src/app/app-assay-json";
import { sampleRowFromDisk, sampleRowToDisk } from "../src/app/sample-positions";

type BuildInput = Parameters<typeof buildAppAssayJson>[0];

function parse(json: unknown) {
  return parseAppAssayJson(JSON.stringify(json), sampleRowFromDisk, sampleRowToDisk);
}

function row(id: string, name: string, segmentation: string, signal: string): AppAssaySampleRow {
  return { id, name, positions: "0:1", segmentation, signal };
}

function build(
  samples: AppAssaySampleRow[],
  analysis?: BuildInput["analysis"],
  assayId: BuildInput["assayId"] = ASSAY_TYPE.KILLING_DEATH_REPORTER,
) {
  return buildAppAssayJson({
    assayId,
    name: "Run",
    dataSourceKind: "nd2",
    dataPath: "/data/run.nd2",
    folderTemplate: { subfolder: "", filename: "" },
    workspacePath: "/ws",
    intervalValue: 10,
    intervalUnit: "minute",
    samples,
    analysis,
    channelDefaults: { segmentation: "0", signal: "1" },
    sampleRowToDisk,
  });
}

describe("app assay.json samples", () => {
  test("writes samples by name and per-sample overrides keyed by sample name", () => {
    const json = build([row("a", " Control ", "0", "1"), row("b", "CAR-T", "2", "1,3")]);
    expect(json.samples).toEqual([
      { name: "Control", positions: "0:1" },
      { name: "CAR-T", positions: "0:1" },
    ]);
    expect(json.analysis).toEqual({
      channels: { segmentation: 0, signal: [1] },
      sampleChannels: [{ sample: "CAR-T", segmentation: 2, signal: [1, 3] }],
    });
  });

  test("drops a stale override when its sample is renamed", () => {
    const json = build([row("a", "Control", "0", "1"), row("b", "Renamed", "0", "1")], {
      channels: { segmentation: 0, signal: [1] },
      sampleChannels: [{ sample: "Old name", segmentation: 2, signal: [3] }],
    });
    expect(json.analysis).toEqual({
      channels: { segmentation: 0, signal: [1] },
    });
  });

  test("round-trips sampleChannels by sample name when loading assay.json", () => {
    const json = build([row("a", "Control", "0", "1"), row("b", "CAR-T", "2", "1,3")]);
    expect(parse(json)).toEqual(json);
  });

  test("preserves the transfection mask area cutoff while segmentation is skipped", () => {
    const json = build(
      [row("a", "Control", "0", "1")],
      { maxMaskArea: 250.5, skipSegment: true },
      ASSAY_TYPE.TRANSFECTION,
    );
    expect(json.analysis?.maxMaskArea).toBe(250.5);
    expect(parse(json)).toEqual(json);
    expect(
      parse({ ...json, type: ASSAY_TYPE.KILLING_ENGAGEMENT }).analysis?.maxMaskArea,
    ).toBeUndefined();
  });

  test("round-trips a zero PI cutoff and drops it for other assays", () => {
    const json = build([row("a", "Control", "0", "1")], { piIntensityThreshold: 0 });
    expect(json.analysis?.piIntensityThreshold).toBe(0);
    expect(parse(json)).toEqual(json);
    expect(
      parse({ ...json, type: ASSAY_TYPE.KILLING_ENGAGEMENT }).analysis?.piIntensityThreshold,
    ).toBeUndefined();
  });

  test("drops retired max onset from legacy transfection assays without changing channel settings", () => {
    const json = build([row("a", "Control", "0", "1")], { skipSegment: true });
    const legacy = {
      ...json,
      type: ASSAY_TYPE.TRANSFECTION,
      analysis: { ...json.analysis, maxOnsetMinutes: 0 },
    };
    expect(parse(legacy)).toEqual({
      ...json,
      type: ASSAY_TYPE.TRANSFECTION,
      analysis: { ...json.analysis, skipSegment: false },
    });
  });

  test("writes positionIndexVersion only for index-encoded assays", () => {
    expect(build([row("a", "Control", "0", "1")]).positionIndexVersion).toBeUndefined();
    const versioned = buildAppAssayJson({
      assayId: ASSAY_TYPE.KILLING_DEATH_REPORTER,
      name: "Run",
      dataSourceKind: "nd2",
      dataPath: "/data/run.nd2",
      folderTemplate: { subfolder: "", filename: "" },
      workspacePath: "/ws",
      intervalValue: 10,
      intervalUnit: "minute",
      samples: [row("a", "Control", "0", "1")],
      channelDefaults: { segmentation: "0", signal: "1" },
      sampleRowToDisk,
      positionIndexVersion: POSITION_INDEX_VERSION,
    });
    expect(versioned.positionIndexVersion).toBe(POSITION_INDEX_VERSION);
    expect(parse(versioned).positionIndexVersion).toBe(POSITION_INDEX_VERSION);
  });

  test("writes Picasso detection knobs for LNP binding and omits them for killing", () => {
    const binding = buildAppAssayJson({
      assayId: ASSAY_TYPE.LNP_BINDING,
      name: "Run",
      dataSourceKind: "nd2",
      dataPath: "/data/run.nd2",
      folderTemplate: { subfolder: "", filename: "" },
      workspacePath: "/ws",
      intervalValue: 1,
      intervalUnit: "minute",
      samples: [row("a", "bound", "0", "1")],
      channelDefaults: { segmentation: "0", signal: "1" },
      sampleRowToDisk,
    });
    expect(binding.analysis).toEqual({
      channels: { segmentation: 0, signal: [1] },
      minGradient: 50,
      boxSize: 7,
    });
    expect(binding.type).toBe(ASSAY_TYPE.LNP_BINDING);

    const killing = build([row("a", "Control", "0", "1")]);
    expect(killing.analysis).toEqual({
      channels: { segmentation: 0, signal: [1] },
    });
  });
});

import { AssayJsonFileSchema, decodeJsonResult, formatSchemaError } from "@lisca/contracts";
import { ASSAY_TYPE, POSITION_INDEX_VERSION } from "@lisca/contracts/assay";
import type {
  AssayAnalysisConfig,
  AssayData,
  AppAssayJson,
  AppAssaySampleRow,
  AppAssaySampleRowFields,
  AppAssayType,
  AppDataSourceKind,
  AppIntervalUnit,
} from "@lisca/contracts/assay";
import {
  ASSAY_DEFAULT_INTERVAL_MINUTES,
  assayUsesBindingDetect,
  assayUsesSkipSegment,
  BINDING_DEFAULT_BOX_SIZE,
  BINDING_DEFAULT_MIN_GRADIENT,
  DEFAULT_FOLDER_SOURCE_TEMPLATE,
} from "@lisca/contracts/assay";
import type { AssaySampleRow } from "@lisca/contracts";
import * as Result from "effect/Result";

import { analysisChannelsFromSamples, assayChannelDefaultsFromAnalysis } from "./sample-positions";

export const ASSAY_CHOICE_LABEL: Record<AppAssayType, string> = {
  [ASSAY_TYPE.TRANSFECTION]: "LNP transfection",
  [ASSAY_TYPE.KILLING_DEATH_REPORTER]: "Killing (death reporter)",
  [ASSAY_TYPE.KILLING_ENGAGEMENT]: "Killing (engagement)",
  [ASSAY_TYPE.LNP_BINDING]: "LNP binding",
};

export {
  ASSAY_DEFAULT_INTERVAL_MINUTES,
  assayUsesBindingDetect,
  assayUsesSkipSegment,
  BINDING_DEFAULT_BOX_SIZE,
  BINDING_DEFAULT_MIN_GRADIENT,
};

export function defaultIntervalMinutesForAssay(assayId: AppAssayType | null): number | null {
  if (!assayId) return null;
  return ASSAY_DEFAULT_INTERVAL_MINUTES[assayId] ?? null;
}

export function analysisConfigForAssay(
  assayId: AppAssayType | null,
  analysis: AssayAnalysisConfig | null | undefined,
): AssayAnalysisConfig | undefined {
  // Schema types are readonly, so each field is set in a fresh object.
  const segment = assayUsesSkipSegment(assayId)
    ? {
        skipSegment: analysis?.skipSegment ?? false,
      }
    : {};
  const binding = assayUsesBindingDetect(assayId)
    ? {
        minGradient: analysis?.minGradient ?? BINDING_DEFAULT_MIN_GRADIENT,
        boxSize: analysis?.boxSize ?? BINDING_DEFAULT_BOX_SIZE,
      }
    : {};

  const channels = analysis?.channels;
  const sampleChannels = analysis?.sampleChannels;
  const maxMaskArea = assayId === ASSAY_TYPE.TRANSFECTION ? analysis?.maxMaskArea : undefined;
  const piIntensityThreshold =
    assayId === ASSAY_TYPE.KILLING_DEATH_REPORTER ? analysis?.piIntensityThreshold : undefined;

  if (
    Object.keys(segment).length === 0 &&
    Object.keys(binding).length === 0 &&
    piIntensityThreshold === undefined &&
    channels == null &&
    (sampleChannels == null || sampleChannels.length === 0)
  ) {
    return undefined;
  }

  return {
    ...segment,
    ...binding,
    ...(maxMaskArea === undefined ? {} : { maxMaskArea }),
    ...(piIntensityThreshold === undefined ? {} : { piIntensityThreshold }),
    ...(channels != null ? { channels } : {}),
    ...(sampleChannels != null && sampleChannels.length > 0 ? { sampleChannels } : {}),
  };
}

export function inferDataSourceKind(path: string): AppDataSourceKind {
  const lower = path.trim().toLowerCase();
  if (lower.endsWith(".nd2")) return "nd2";
  if (lower.endsWith(".czi")) return "czi";
  if (path.trim()) return "folder";
  return null;
}

export function buildAssayData(input: {
  kind: AppDataSourceKind;
  path: string;
  folderTemplate?: { subfolder: string; filename: string };
}): AssayData {
  const path = input.path;
  if (input.kind === "folder") {
    return {
      type: "folder",
      path,
      template: {
        subfolder:
          input.folderTemplate?.subfolder ?? DEFAULT_FOLDER_SOURCE_TEMPLATE.subfolderTemplate,
        filename: input.folderTemplate?.filename ?? DEFAULT_FOLDER_SOURCE_TEMPLATE.filenameTemplate,
      },
    };
  }
  if (input.kind === "czi") {
    return { type: "czi", path };
  }
  // Default nd2 when kind is null/nd2 — path may still be empty while editing.
  return { type: "nd2", path };
}

export function dataSourceKindFromAssayData(data: AssayData): AppDataSourceKind {
  return data.type;
}

export function buildAppAssayJson({
  assayId,
  name,
  dataSourceKind,
  dataPath,
  folderTemplate,
  workspacePath,
  intervalValue,
  intervalUnit,
  samples,
  analysis,
  channelDefaults,
  sampleRowToDisk,
  positionIndexVersion,
}: {
  assayId: AppAssayType;
  name: string;
  dataSourceKind: AppDataSourceKind;
  dataPath: string;
  folderTemplate: { subfolder: string; filename: string };
  workspacePath: string;
  intervalValue: number | null;
  intervalUnit: AppIntervalUnit;
  samples: AppAssaySampleRow[];
  analysis?: AssayAnalysisConfig | null | undefined;
  /** Typed assay-wide segmentation and signal channels. Card fields are overrides. */
  channelDefaults: { segmentation: string; signal: string };
  sampleRowToDisk: (row: AppAssaySampleRow) => AssaySampleRow;
  /** Omit until samples[].positions are 0-based source indices. */
  positionIndexVersion?: number | null | undefined;
}): AppAssayJson {
  const derivedChannels = analysisChannelsFromSamples(channelDefaults, samples);
  // Overrides are keyed by sample name: once channels are derived from the rows, drop any
  // previous `sampleChannels` so a renamed sample never leaves a stale override behind.
  const { sampleChannels: _previousOverrides, ...analysisWithoutOverrides } = analysis ?? {};
  const analysisSection = analysisConfigForAssay(assayId, {
    ...(derivedChannels.channels ? analysisWithoutOverrides : analysis),
    ...derivedChannels,
  });
  return {
    type: assayId,
    name,
    data: buildAssayData({
      kind: dataSourceKind ?? inferDataSourceKind(dataPath),
      path: dataPath,
      folderTemplate,
    }),
    workspace: { path: workspacePath },
    interval: { value: intervalValue, unit: intervalUnit },
    samples: samples.map(sampleRowToDisk),
    ...(analysisSection ? { analysis: analysisSection } : {}),
    ...(positionIndexVersion === POSITION_INDEX_VERSION
      ? { positionIndexVersion: POSITION_INDEX_VERSION }
      : {}),
  };
}

/** Display label for memory / work-session UI (not persisted as assayLabel). */
export function assayDisplayLabel(assay: Pick<AppAssayJson, "type" | "name">): string {
  const name = assay.name.trim();
  return name || ASSAY_CHOICE_LABEL[assay.type];
}

export function parseAppAssayJson(
  contents: string,
  sampleRowFromDisk: (
    row: AssaySampleRow,
    analysis?: AssayAnalysisConfig | null,
  ) => AppAssaySampleRowFields,
  sampleRowToDisk: (row: AppAssaySampleRow) => AssaySampleRow,
): AppAssayJson {
  const decoded = decodeJsonResult(AssayJsonFileSchema)(contents);
  if (Result.isFailure(decoded)) {
    throw new Error(`Invalid assay.json: ${formatSchemaError(decoded.failure)}`);
  }

  const root = decoded.success;
  const samples: AppAssaySampleRow[] = root.samples.map((row, index) => ({
    id: `sample:${index}`,
    ...sampleRowFromDisk(row, root.analysis),
  }));

  const folderTemplate =
    root.data.type === "folder"
      ? root.data.template
      : {
          subfolder: DEFAULT_FOLDER_SOURCE_TEMPLATE.subfolderTemplate,
          filename: DEFAULT_FOLDER_SOURCE_TEMPLATE.filenameTemplate,
        };

  return buildAppAssayJson({
    assayId: root.type,
    name: root.name,
    dataSourceKind: dataSourceKindFromAssayData(root.data),
    dataPath: root.data.path,
    folderTemplate,
    workspacePath: root.workspace.path,
    intervalValue: root.interval.value,
    intervalUnit: root.interval.unit,
    samples,
    analysis: root.analysis,
    channelDefaults: assayChannelDefaultsFromAnalysis(root.analysis),
    sampleRowToDisk,
    positionIndexVersion: root.positionIndexVersion ?? null,
  });
}

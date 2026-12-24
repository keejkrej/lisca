import {
  ASSAY_DEFAULT_INTERVAL_MINUTES,
  analysisConfigForAssay,
  buildAppAssayJson,
  defaultIntervalMinutesForAssay,
  parseAppAssayJson,
} from "@lisca/client/app-assay-json";
import {
  ASSAY_TYPE,
  DEFAULT_FOLDER_SOURCE_TEMPLATE,
  POSITION_INDEX_VERSION,
  type AppAssayId,
  type AppDataSourceKind,
  type AppIntervalUnit,
} from "@lisca/client/app/assay-document";
import { validateAssayForAnalysis } from "@lisca/client/app/assay-validation";
import {
  assayChannelDefaultsFromAnalysis,
  expandStoredPositions,
  formatSignalChannels,
  isValidStoredPositions,
  sampleRowFromDisk,
  sampleRowToDisk,
  storedPositionRanges,
} from "@lisca/client/app/sample-positions";
import { migrateStoredPositions, type PositionCatalog } from "@lisca/client/app/position-index";

import type {
  AssayDocument,
  MetadataAnalysis,
  MetadataDocument,
  MetadataForm,
  MetadataSample,
  SourceDescriptor,
  SourceInspection,
} from "./types";

const sampleRow = (id: string, name: string): MetadataSample => ({
  id,
  name,
  positions: "",
  segmentation: "",
  signal: "",
});

export const emptyMetadataForm = (workspacePath: string): MetadataForm => ({
  assayId: ASSAY_TYPE.TRANSFECTION,
  name: "",
  dataSourceKind: null,
  dataPath: "",
  folderTemplate: {
    subfolder: DEFAULT_FOLDER_SOURCE_TEMPLATE.subfolderTemplate,
    filename: DEFAULT_FOLDER_SOURCE_TEMPLATE.filenameTemplate,
  },
  workspacePath,
  intervalValue: defaultIntervalMinutesForAssay(ASSAY_TYPE.TRANSFECTION),
  intervalUnit: "minute",
  samples: [sampleRow("sample:0", ""), sampleRow("sample:1", "")],
  segmentationChannel: "",
  signalChannel: "",
  piIntensityThreshold: "",
  analysis: { skipSegment: false },
  positionIndexVersion: POSITION_INDEX_VERSION,
});

const cloneRows = (rows: ReadonlyArray<MetadataSample>): MetadataSample[] =>
  rows.map((row) => ({ ...row }));

/**
 * The form the Metadata stage edits, from the canonical document.
 *
 * The conversion is the same one the legacy wizard uses:
 * `sampleRowFromDisk` splits channel overrides from the shared analysis
 * channels, and `assayChannelDefaultsFromAnalysis` restores the shared fields.
 */
export const formFromDocument = (document: AssayDocument): MetadataForm => {
  const root = document.summary;
  if (root === null) {
    return emptyMetadataForm(document.path.length > 0 ? document.path : "");
  }
  const assayId = root.type;
  const analysis = analysisConfigForAssay(assayId, root.analysis) ?? null;
  const channelDefaults = assayChannelDefaultsFromAnalysis(root.analysis);
  const folderTemplate =
    root.data.type === "folder" ? root.data.template : emptyMetadataForm("").folderTemplate;
  return {
    assayId,
    name: root.name,
    dataSourceKind: root.data.type,
    dataPath: root.data.path,
    folderTemplate: {
      subfolder: folderTemplate.subfolder,
      filename: folderTemplate.filename,
    },
    workspacePath: root.workspace.path.length > 0 ? root.workspace.path : document.path,
    intervalValue: root.interval.value,
    intervalUnit: root.interval.unit,
    samples: root.samples.map((row, index) => ({
      id: `sample:${index}`,
      ...sampleRowFromDisk(row, root.analysis),
    })),
    segmentationChannel: channelDefaults.segmentation,
    signalChannel: channelDefaults.signal,
    piIntensityThreshold: analysis?.piIntensityThreshold?.toString() ?? "",
    analysis,
    positionIndexVersion: root.positionIndexVersion ?? null,
  };
};

export const documentFromJson = (
  workspacePath: string,
  json: string,
  errors: ReadonlyArray<string> = [],
): AssayDocument => {
  if (json.trim() === "") {
    return {
      version: 1,
      path: workspacePath,
      valid: false,
      errors: [...errors],
      json,
      summary: null,
    };
  }
  try {
    const summary = parseAppAssayJson(json, sampleRowFromDisk, sampleRowToDisk);
    return {
      version: 1,
      path: workspacePath,
      valid: errors.length === 0,
      errors: [...errors],
      json,
      summary,
    };
  } catch (cause) {
    const reason = cause instanceof Error ? cause.message : String(cause);
    return {
      version: 1,
      path: workspacePath,
      valid: false,
      errors: [...errors, reason],
      json,
      summary: null,
    };
  }
};

export const invalidPiIntensityThreshold = (form: MetadataForm): boolean =>
  form.assayId === ASSAY_TYPE.KILLING_DEATH_REPORTER &&
  form.piIntensityThreshold.trim() !== "" &&
  !Number.isFinite(Number(form.piIntensityThreshold));

export const formToDocument = (form: MetadataForm): MetadataDocument => {
  const assayId = form.assayId ?? ASSAY_TYPE.TRANSFECTION;
  const { piIntensityThreshold: _savedThreshold, ...analysis } =
    (form.analysis as MetadataAnalysis | null) ?? {};
  const threshold = form.piIntensityThreshold.trim();
  return buildAppAssayJson({
    assayId,
    name: form.name,
    dataSourceKind: form.dataSourceKind,
    dataPath: form.dataPath,
    folderTemplate: form.folderTemplate,
    workspacePath: form.workspacePath,
    intervalValue: form.intervalValue,
    intervalUnit: form.intervalUnit,
    samples: cloneRows(form.samples),
    analysis: {
      ...analysis,
      ...(threshold !== "" && !invalidPiIntensityThreshold(form)
        ? { piIntensityThreshold: Number(threshold) }
        : {}),
    },
    channelDefaults: {
      segmentation: form.segmentationChannel,
      signal: form.signalChannel,
    },
    sampleRowToDisk,
    positionIndexVersion: form.positionIndexVersion,
  });
};

/** The exact text a save writes. Deterministic, so dirty tracking is a compare. */
export const formToJson = (form: MetadataForm): string =>
  `${JSON.stringify(formToDocument(form), null, 2)}\n`;

export const validateForm = (form: MetadataForm): ReadonlyArray<string> => {
  const result = validateAssayForAnalysis({
    assayId: form.assayId,
    name: form.name,
    dataPath: form.dataPath,
    workspacePath: form.workspacePath,
    intervalValue: form.intervalValue,
    intervalUnit: form.intervalUnit as AppIntervalUnit,
    samples: cloneRows(form.samples),
    segmentationChannel: form.segmentationChannel,
    signalChannel: form.signalChannel,
  });
  return [
    ...(result.ok ? [] : result.errors),
    ...(invalidPiIntensityThreshold(form) ? ["Enter a finite PI intensity threshold."] : []),
  ];
};

export const assayDisplayName = (assayId: AppAssayId | null): string =>
  assayId === null ? "Assay" : assayId;

/** Switching an assay keeps a deliberate interval but moves a default with the assay. */
export const formWithAssayId = (form: MetadataForm, nextAssayId: AppAssayId): MetadataForm => {
  const oldDefault = defaultIntervalMinutesForAssay(form.assayId);
  const nextDefault = defaultIntervalMinutesForAssay(nextAssayId);
  return {
    ...form,
    assayId: nextAssayId,
    intervalValue:
      form.intervalValue === null || form.intervalValue === oldDefault
        ? nextDefault
        : form.intervalValue,
    analysis: analysisConfigForAssay(nextAssayId, form.analysis) ?? null,
  };
};

export const inferSourceKind = (path: string): AppDataSourceKind => {
  const lower = path.trim().toLowerCase();
  if (lower.endsWith(".nd2")) return "nd2";
  if (lower.endsWith(".czi")) return "czi";
  return path.trim() === "" ? null : "folder";
};

const separator = (path: string): string => (path.includes("\\") ? "\\" : "/");

/** Parent folder without importing Node's `path` into the browser bundle. */
export const parentPathOf = (path: string): string | null => {
  const trimmed = path.trim().replace(/[\\/]+$/, "");
  if (trimmed === "") return null;
  const index = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  if (index < 0) return null;
  if (index === 0) return separator(trimmed);
  if (index === 2 && /^[A-Za-z]:/.test(trimmed)) return trimmed.slice(0, 3);
  return trimmed.slice(0, index);
};

export const joinPath = (parent: string, name: string): string => {
  const trimmed = name.trim();
  if (trimmed === "") return parent;
  return `${parent.replace(/[\\/]+$/, "")}${separator(parent)}${trimmed}`;
};

export const formWithDataSourcePath = (form: MetadataForm, path: string): MetadataForm => ({
  ...form,
  dataPath: path,
  dataSourceKind: inferSourceKind(path),
});

export const sourceDescriptorFromForm = (form: MetadataForm): SourceDescriptor | undefined => {
  const kind = form.dataSourceKind ?? inferSourceKind(form.dataPath);
  if (kind === null || form.dataPath.trim() === "") return undefined;
  if (kind === "folder") {
    return {
      kind,
      path: form.dataPath,
      subfolderTemplate: form.folderTemplate.subfolder,
      filenameTemplate: form.folderTemplate.filename,
    };
  }
  return { kind, path: form.dataPath };
};

export const positionCatalogFromInspection = (
  inspection: SourceInspection,
): PositionCatalog | null => {
  if (inspection.kind !== "folder" && inspection.kind !== "nd2" && inspection.kind !== "czi") {
    return null;
  }
  return {
    kind: inspection.kind,
    ids: [...inspection.positions],
    labels:
      inspection.labels.length === inspection.positions.length
        ? [...inspection.labels]
        : inspection.positions.map((value, index) =>
            inspection.kind === "folder" ? String(value) : String(index + 1),
          ),
  };
};

export const samplePositionIndices = (
  positions: string,
  version: number | null,
  catalog: PositionCatalog | null,
): { positions: string; error: string | null } => {
  if (version !== null && version !== POSITION_INDEX_VERSION)
    return { positions: "", error: `Unsupported position index version ${version}.` };
  if (positions.trim() === "") return { positions: "", error: null };
  if (
    !isValidStoredPositions(positions) ||
    positions.match(/\d+/g)?.some((number) => !Number.isSafeInteger(Number(number)))
  )
    return {
      positions: "",
      error: `Invalid stored positions "${positions}". Re-select positions.`,
    };
  if (catalog === null)
    return version === POSITION_INDEX_VERSION
      ? { positions, error: null }
      : { positions: "", error: `Inspect the source to resolve stored positions "${positions}".` };
  // The number of positions in an inclusive range cannot exceed the catalog.
  if (storedPositionRanges(positions).some(({ start, end }) => end - start >= catalog.ids.length))
    return {
      positions: "",
      error: `Stored positions "${positions}" exceed this source. Re-select positions.`,
    };
  const resolved = migrateStoredPositions(positions, version, catalog);
  return resolved.ok
    ? { positions: resolved.positions, error: null }
    : { positions: "", error: resolved.error };
};

// Older results predate the native publication's sample map. Match
// sample_pack_dirnames and resolve stored indices through the actual source.
export const assaySampleOwnership = (form: MetadataForm, scan: SourceInspection) => {
  const catalog = positionCatalogFromInspection(scan);
  if (!catalog) return null;
  const folders = form.samples.map(
    ({ name }) =>
      name
        .trim()
        .replace(/[<>:"/\\|?*\p{Cc}\p{White_Space}]+/gu, "_")
        .replace(/^[_.]+|[_.]+$/g, "") || "sample",
  );
  const entries = new Map<string, number[]>();
  const names = new Map<string, string>();
  for (const [index, sample] of form.samples.entries()) {
    const folder = folders[index]!;
    const key =
      folders.indexOf(folder) === folders.lastIndexOf(folder) ? folder : [index, folder].join("_");
    const resolved = samplePositionIndices(sample.positions, form.positionIndexVersion, catalog);
    if (resolved.error || entries.has(key)) return null;
    names.set(key, sample.name.trim());
    entries.set(
      key,
      expandStoredPositions(resolved.positions).map((i) => catalog.ids[i]!),
    );
  }
  return { samples: Object.fromEntries(entries), names };
};

export const channelText = (value: number | ReadonlyArray<number> | null): string => {
  if (value === null) return "";
  return Array.isArray(value) ? formatSignalChannels(value as readonly number[]) : String(value);
};

/** Unused imports are intentionally re-exported for the view's helpers. */
export {
  ASSAY_DEFAULT_INTERVAL_MINUTES,
  ASSAY_TYPE,
  analysisConfigForAssay,
  defaultIntervalMinutesForAssay,
  formatSignalChannels,
  sampleRowToDisk,
};

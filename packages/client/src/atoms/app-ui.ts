import type {
  AssayAnalysisConfig,
  AppAssayId as AssayId,
  AppAssayJson,
  AppAssaySampleRow as BasicInfoSampleRow,
  AppIntervalUnit as IntervalUnit,
  AppDataSourceKind,
  EnabledAppAssayId,
} from "@lisca/contracts/assay";
import {
  ASSAY_TYPE,
  ENABLED_APP_ASSAY_IDS,
  DEFAULT_FOLDER_SOURCE_TEMPLATE,
  POSITION_INDEX_VERSION,
} from "@lisca/contracts/assay";
import { liscaSessionStorage, readStorageJson, writeStorageJson } from "@lisca/utils";
import { Atom } from "effect/reactivity";

import {
  ASSAY_CHOICE_LABEL,
  analysisConfigForAssay,
  assayUsesBindingDetect,
  assayUsesSkipSegment,
  buildAppAssayJson as buildAppAssayJsonCore,
  dataSourceKindFromAssayData,
  defaultIntervalMinutesForAssay,
  inferDataSourceKind,
  parseAppAssayJson as parseAppAssayJsonCore,
} from "../app/app-assay-json";
import {
  assayChannelDefaultsFromAnalysis,
  formatSamplePositions,
  normalizeStoredPositions,
  sampleRowFromDisk,
  sampleRowToDisk,
  withoutInheritedChannelOverrides,
} from "../app/sample-positions";
import {
  isBasicInfoDirty as isBasicInfoDirtyCore,
  serializeBasicInfoSnapshot as serializeBasicInfoSnapshotCore,
} from "../app/wizard-state";

export type { AssayId, BasicInfoSampleRow, AppAssayJson, AppDataSourceKind, IntervalUnit };

/** @deprecated Prefer IntervalUnit */
export type TimelapseUnit = IntervalUnit;

export type AppStep = "chooseAssay" | "metadata" | "alignPattern";
export type InfoStep = 1 | 2;

export { ASSAY_CHOICE_LABEL, assayDisplayLabel, inferDataSourceKind } from "../app/app-assay-json";

const INTERVAL_UNIT_SET = new Set<IntervalUnit>(["second", "minute", "hour"]);
const ENABLED_ASSAY_IDS = new Set<EnabledAppAssayId>(ENABLED_APP_ASSAY_IDS);
const DEFAULT_ASSAY_ID: AssayId = ASSAY_TYPE.TRANSFECTION;

function nextSampleId(samples: readonly BasicInfoSampleRow[]): string {
  let maxIndex = -1;
  for (const row of samples) {
    const match = /^sample:(\d+)$/.exec(row.id);
    if (match) {
      const parsed = Number.parseInt(match[1]!, 10);
      if (parsed > maxIndex) maxIndex = parsed;
    }
  }
  return `sample:${Math.max(maxIndex + 1, samples.length)}`;
}

function emptySampleRow(id: string): BasicInfoSampleRow {
  return {
    id,
    name: "",
    positions: "",
    segmentation: "",
    signal: "",
  };
}

function isIntervalUnit(value: unknown): value is IntervalUnit {
  return typeof value === "string" && INTERVAL_UNIT_SET.has(value as IntervalUnit);
}

function enabledAssayId(assayId: AssayId | null): AssayId | null {
  if (assayId && ENABLED_ASSAY_IDS.has(assayId as EnabledAppAssayId)) {
    return assayId;
  }
  return DEFAULT_ASSAY_ID;
}

export function basicInfoAssayTitle(assayId: AssayId | null): string {
  if (!assayId) return "Assay";
  return `${ASSAY_CHOICE_LABEL[assayId]} assay`;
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
  positionIndexVersion,
}: {
  assayId: AssayId;
  name: string;
  dataSourceKind: AppDataSourceKind;
  dataPath: string;
  folderTemplate: { subfolder: string; filename: string };
  workspacePath: string;
  intervalValue: number | null;
  intervalUnit: IntervalUnit;
  samples: BasicInfoSampleRow[];
  analysis?: AssayAnalysisConfig | null | undefined;
  channelDefaults: { segmentation: string; signal: string };
  positionIndexVersion?: number | null | undefined;
}): AppAssayJson {
  return buildAppAssayJsonCore({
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
  });
}

export function parseAppAssayJson(contents: string): AppAssayJson {
  return parseAppAssayJsonCore(contents, sampleRowFromDisk, sampleRowToDisk);
}

export type AppWizardState = {
  assayId: AssayId | null;
  infoStep: InfoStep;
  name: string;
  dataSourceKind: AppDataSourceKind;
  dataPath: string;
  folderTemplate: { subfolder: string; filename: string };
  workspacePath: string;
  intervalValue: number | null;
  intervalUnit: IntervalUnit;
  samples: BasicInfoSampleRow[];
  /** Assay-wide segmentation channel, as typed. Sample cards may override it. */
  segmentationChannel: string;
  /** Assay-wide signal channels, comma-separated. Sample cards may override them. */
  signalChannel: string;
  /** Assay-dependent analysis options. */
  analysis: AssayAnalysisConfig | null;
  /** 1 once samples[].positions are 0-based source indices. Null = legacy encoding. */
  positionIndexVersion: number | null;
  basicInfoSavedSnapshot: string | null;
};

/** Build on-disk assay.json from the current wizard state. */
export function buildAppAssayJsonFromWizard(
  state: Pick<
    AppWizardState,
    | "assayId"
    | "name"
    | "dataSourceKind"
    | "dataPath"
    | "folderTemplate"
    | "workspacePath"
    | "intervalValue"
    | "intervalUnit"
    | "samples"
    | "segmentationChannel"
    | "signalChannel"
    | "analysis"
    | "positionIndexVersion"
  >,
): AppAssayJson {
  return buildAppAssayJson({
    assayId: state.assayId ?? ASSAY_TYPE.TRANSFECTION,
    name: state.name,
    dataSourceKind: state.dataSourceKind,
    dataPath: state.dataPath,
    folderTemplate: state.folderTemplate,
    workspacePath: state.workspacePath,
    intervalValue: state.intervalValue,
    intervalUnit: state.intervalUnit,
    samples: state.samples,
    analysis: state.analysis,
    channelDefaults: {
      segmentation: state.segmentationChannel,
      signal: state.signalChannel,
    },
    positionIndexVersion: state.positionIndexVersion,
  });
}

export function serializeBasicInfoSnapshot(
  state: Pick<
    AppWizardState,
    | "assayId"
    | "name"
    | "dataSourceKind"
    | "dataPath"
    | "folderTemplate"
    | "workspacePath"
    | "intervalValue"
    | "intervalUnit"
    | "samples"
    | "segmentationChannel"
    | "signalChannel"
    | "analysis"
    | "positionIndexVersion"
  >,
): string {
  return serializeBasicInfoSnapshotCore(state);
}

/** Unsaved when the wizard differs from its last save, or from a blank assay of its type. */
export function isBasicInfoDirty(state: AppWizardState): boolean {
  return isBasicInfoDirtyCore(
    state,
    serializeBasicInfoSnapshot(createBlankWizardData(state.assayId)),
  );
}

const initialFolderTemplate = {
  subfolder: DEFAULT_FOLDER_SOURCE_TEMPLATE.subfolderTemplate,
  filename: DEFAULT_FOLDER_SOURCE_TEMPLATE.filenameTemplate,
};

const initialAnalysis: AssayAnalysisConfig | null =
  analysisConfigForAssay(DEFAULT_ASSAY_ID, null) ?? null;

function cloneSampleRow(
  id: string,
  row: Partial<BasicInfoSampleRow> & { positionStart?: string; positionFinish?: string },
): BasicInfoSampleRow {
  const positions =
    typeof row.positions === "string"
      ? normalizeStoredPositions(row.positions)
      : formatSamplePositions(row.positionStart ?? "", row.positionFinish ?? "");
  return {
    id,
    name: row.name ?? "",
    positions,
    segmentation: row.segmentation ?? "",
    signal: row.signal ?? "",
  };
}

function cloneSamples(samples: BasicInfoSampleRow[]): BasicInfoSampleRow[] {
  return samples.map((row, index) => cloneSampleRow(row.id ? row.id : `sample:${index}`, row));
}

function mergeAppState(persisted: unknown, current: AppWizardState): AppWizardState {
  const persistedState = persisted as Partial<AppWizardState> & {
    info1?: {
      name?: string;
      dataPath?: string;
      saveTo?: string;
      folderSubfolderTemplate?: string;
      folderFilenameTemplate?: string;
    };
    info2?: { timelapseAmount?: number | null; timelapseUnit?: IntervalUnit };
    info3?: { samples?: BasicInfoSampleRow[] };
  };
  const assayId = enabledAssayId(persistedState.assayId ?? current.assayId);

  const name = persistedState.name ?? persistedState.info1?.name ?? current.name;
  const dataPath = persistedState.dataPath ?? persistedState.info1?.dataPath ?? current.dataPath;
  const workspacePath =
    persistedState.workspacePath ?? persistedState.info1?.saveTo ?? current.workspacePath;
  const folderTemplate = persistedState.folderTemplate ?? {
    subfolder: persistedState.info1?.folderSubfolderTemplate ?? current.folderTemplate.subfolder,
    filename: persistedState.info1?.folderFilenameTemplate ?? current.folderTemplate.filename,
  };
  const loadedSamples = persistedState.samples
    ? cloneSamples(persistedState.samples)
    : persistedState.info3?.samples
      ? cloneSamples(persistedState.info3.samples)
      : current.samples;
  const hasChannelFields =
    typeof persistedState.segmentationChannel === "string" ||
    typeof persistedState.signalChannel === "string";
  let segmentationChannel = current.segmentationChannel;
  let signalChannel = current.signalChannel;
  let samples = loadedSamples;
  if (hasChannelFields) {
    segmentationChannel =
      typeof persistedState.segmentationChannel === "string"
        ? persistedState.segmentationChannel
        : "";
    signalChannel =
      typeof persistedState.signalChannel === "string" ? persistedState.signalChannel : "";
  } else {
    const fromAnalysis = assayChannelDefaultsFromAnalysis(persistedState.analysis);
    if (fromAnalysis.segmentation || fromAnalysis.signal) {
      segmentationChannel = fromAnalysis.segmentation;
      signalChannel = fromAnalysis.signal;
    } else {
      const first = loadedSamples.find((row) => row.segmentation.trim() || row.signal.trim());
      segmentationChannel = first?.segmentation ?? "";
      signalChannel = first?.signal ?? "";
    }
    samples = withoutInheritedChannelOverrides(loadedSamples, {
      segmentation: segmentationChannel,
      signal: signalChannel,
    });
  }

  let intervalValue = current.intervalValue;
  if (persistedState.intervalValue !== undefined) {
    intervalValue = persistedState.intervalValue;
  } else if (persistedState.info2?.timelapseAmount !== undefined) {
    intervalValue = persistedState.info2.timelapseAmount;
  }

  let intervalUnit = current.intervalUnit;
  if (persistedState.intervalUnit !== undefined && isIntervalUnit(persistedState.intervalUnit)) {
    intervalUnit = persistedState.intervalUnit;
  } else if (
    persistedState.info2?.timelapseUnit !== undefined &&
    isIntervalUnit(persistedState.info2.timelapseUnit)
  ) {
    intervalUnit = persistedState.info2.timelapseUnit;
  }

  return {
    ...current,
    assayId,
    infoStep: persistedState.infoStep ?? current.infoStep,
    name,
    dataSourceKind: persistedState.dataSourceKind ?? inferDataSourceKind(dataPath),
    dataPath,
    folderTemplate,
    workspacePath,
    intervalValue,
    intervalUnit,
    samples,
    segmentationChannel,
    signalChannel,
    analysis:
      persistedState.analysis !== undefined
        ? (analysisConfigForAssay(assayId, persistedState.analysis) ?? null)
        : current.analysis,
    positionIndexVersion:
      persistedState.positionIndexVersion !== undefined
        ? persistedState.positionIndexVersion
        : persistedState.samples
          ? null
          : current.positionIndexVersion,
    basicInfoSavedSnapshot:
      typeof persistedState.basicInfoSavedSnapshot === "string"
        ? persistedState.basicInfoSavedSnapshot
        : null,
  };
}

export const APP_SESSION_KEY = "lisca-session";

function createInitialWizardData(): AppWizardState {
  return {
    assayId: DEFAULT_ASSAY_ID,
    infoStep: 1,
    name: "",
    dataSourceKind: null,
    dataPath: "",
    folderTemplate: { ...initialFolderTemplate },
    workspacePath: "",
    intervalValue: defaultIntervalMinutesForAssay(DEFAULT_ASSAY_ID),
    intervalUnit: "minute",
    samples: [emptySampleRow("sample:0"), emptySampleRow("sample:1")],
    segmentationChannel: "",
    signalChannel: "",
    analysis: initialAnalysis,
    positionIndexVersion: POSITION_INDEX_VERSION,
    basicInfoSavedSnapshot: null,
  };
}

export function readAppSession(): AppWizardState | null {
  const parsed = readStorageJson<{ state?: Partial<AppWizardState> }>(
    liscaSessionStorage(),
    APP_SESSION_KEY,
  );
  if (!parsed) return null;
  const persisted = parsed.state ?? (parsed as Partial<AppWizardState>);
  return mergeAppState(persisted, createInitialWizardData());
}

function writeAppSession(state: AppWizardState): void {
  writeStorageJson(liscaSessionStorage(), APP_SESSION_KEY, { state });
}

/** A blank (never saved) assay of `assayId`, with that assay's defaults. */
function createBlankWizardData(assayId: AssayId | null): AppWizardState {
  const nextAssayId = enabledAssayId(assayId);
  const blank = createInitialWizardData();
  return {
    ...blank,
    assayId: nextAssayId,
    intervalValue: defaultIntervalMinutesForAssay(nextAssayId),
    analysis: analysisConfigForAssay(nextAssayId, blank.analysis) ?? null,
  };
}

export function createInitialAppWizardState(): AppWizardState {
  return createInitialWizardData();
}

export const appWizardAtom = Atom.make(createInitialWizardData()).pipe(Atom.keepAlive);

type StateUpdater<T> = T | ((current: T) => T);

function patchAppWizard(
  set: (update: StateUpdater<AppWizardState>) => void,
  patch: Partial<AppWizardState> | ((state: AppWizardState) => AppWizardState),
): void {
  set((state) => {
    const next = typeof patch === "function" ? patch(state) : { ...state, ...patch };
    writeAppSession(next);
    return next;
  });
}

export const appWizardActions = {
  setInfoStep(set: (update: StateUpdater<AppWizardState>) => void, infoStep: InfoStep) {
    patchAppWizard(set, { infoStep });
  },
  setDataSourceKind(
    set: (update: StateUpdater<AppWizardState>) => void,
    dataSourceKind: AppDataSourceKind,
  ) {
    patchAppWizard(set, { dataSourceKind });
  },
  loadAssayJson(set: (update: StateUpdater<AppWizardState>) => void, assayJson: AppAssayJson) {
    const nextAssayId = enabledAssayId(assayJson.type) ?? DEFAULT_ASSAY_ID;
    const dataSourceKind = dataSourceKindFromAssayData(assayJson.data);
    const folderTemplate =
      assayJson.data.type === "folder" ? assayJson.data.template : { ...initialFolderTemplate };
    const samples = cloneSamples(
      assayJson.samples.map((row, index) => ({
        id: `sample:${index}`,
        ...sampleRowFromDisk(row, assayJson.analysis),
      })),
    );
    const channelDefaults = assayChannelDefaultsFromAnalysis(assayJson.analysis);
    const nextAnalysis = analysisConfigForAssay(nextAssayId, assayJson.analysis) ?? null;
    const positionIndexVersion = assayJson.positionIndexVersion ?? null;
    patchAppWizard(set, {
      assayId: nextAssayId,
      infoStep: 1,
      name: assayJson.name,
      dataSourceKind,
      dataPath: assayJson.data.path,
      folderTemplate,
      workspacePath: assayJson.workspace.path,
      intervalValue: assayJson.interval.value,
      intervalUnit: assayJson.interval.unit,
      samples,
      segmentationChannel: channelDefaults.segmentation,
      signalChannel: channelDefaults.signal,
      analysis: nextAnalysis,
      positionIndexVersion,
      basicInfoSavedSnapshot: JSON.stringify(
        buildAppAssayJson({
          assayId: nextAssayId,
          name: assayJson.name,
          dataSourceKind,
          dataPath: assayJson.data.path,
          folderTemplate,
          workspacePath: assayJson.workspace.path,
          intervalValue: assayJson.interval.value,
          intervalUnit: assayJson.interval.unit,
          samples,
          analysis: nextAnalysis,
          channelDefaults,
          positionIndexVersion,
        }),
      ),
    });
  },
  /** Start a blank assay of `assayId`, dropping the current document (like File â†’ New). */
  newAssay(set: (update: StateUpdater<AppWizardState>) => void, assayId: AssayId | null) {
    patchAppWizard(set, () => createBlankWizardData(assayId));
  },
  setAssayId(set: (update: StateUpdater<AppWizardState>) => void, assayId: AssayId | null) {
    const nextAssayId = enabledAssayId(assayId);
    patchAppWizard(set, (current) => {
      const priorDefault = defaultIntervalMinutesForAssay(current.assayId);
      const nextDefault = defaultIntervalMinutesForAssay(nextAssayId);
      return {
        ...current,
        assayId: nextAssayId,
        intervalValue:
          current.intervalValue == null || current.intervalValue === priorDefault
            ? nextDefault
            : current.intervalValue,
        analysis: analysisConfigForAssay(nextAssayId, current.analysis) ?? null,
      };
    });
  },
  setAnalysis(
    set: (update: StateUpdater<AppWizardState>) => void,
    patch: Partial<AssayAnalysisConfig>,
  ) {
    patchAppWizard(set, (current) => {
      if (!assayUsesSkipSegment(current.assayId) && !assayUsesBindingDetect(current.assayId)) {
        return { ...current, analysis: null };
      }
      return {
        ...current,
        analysis:
          analysisConfigForAssay(current.assayId, { ...current.analysis, ...patch }) ?? null,
      };
    });
  },
  patchWizard(set: (update: StateUpdater<AppWizardState>) => void, patch: Partial<AppWizardState>) {
    patchAppWizard(set, patch);
  },
  updateSample(
    set: (update: StateUpdater<AppWizardState>) => void,
    index: number,
    patch: Partial<BasicInfoSampleRow>,
  ) {
    patchAppWizard(set, (current) => ({
      ...current,
      samples: current.samples.map((row, i) => (i === index ? { ...row, ...patch } : row)),
    }));
  },
  addSample(set: (update: StateUpdater<AppWizardState>) => void) {
    patchAppWizard(set, (current) => {
      const id = nextSampleId(current.samples);
      return {
        ...current,
        samples: [...current.samples, emptySampleRow(id)],
      };
    });
  },
  removeSample(set: (update: StateUpdater<AppWizardState>) => void, index: number) {
    patchAppWizard(set, (current) => ({
      ...current,
      samples: current.samples.filter((_, i) => i !== index),
    }));
  },
  setBasicInfoSavedSnapshot(
    set: (update: StateUpdater<AppWizardState>) => void,
    basicInfoSavedSnapshot: string | null,
  ) {
    patchAppWizard(set, { basicInfoSavedSnapshot });
  },
};

export type AppWizardData = ReturnType<typeof createInitialAppWizardState>;

export type AppWizardActions = typeof appWizardActions;

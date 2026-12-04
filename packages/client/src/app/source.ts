import type { AlignerSource, FrameRequest, WorkspaceScan } from "@lisca/contracts";
import type { AppAssaySampleRow } from "@lisca/contracts/assay";
import { ASSAY_TYPE, DEFAULT_FOLDER_SOURCE_TEMPLATE } from "@lisca/contracts/assay";

export function toAppSource(input: {
  kind: AlignerSource["kind"] | null;
  dataPath: string;
  folderTemplate?: { subfolder: string; filename: string };
}): AlignerSource | null {
  const trimmed = input.dataPath.trim();
  if (!trimmed || !input.kind) return null;
  if (input.kind === "folder") {
    return {
      kind: "folder",
      path: trimmed,
      subfolderTemplate:
        input.folderTemplate?.subfolder.trim() || DEFAULT_FOLDER_SOURCE_TEMPLATE.subfolderTemplate,
      filenameTemplate:
        input.folderTemplate?.filename.trim() || DEFAULT_FOLDER_SOURCE_TEMPLATE.filenameTemplate,
    };
  }
  return { kind: input.kind, path: trimmed } as AlignerSource;
}

function parseChannel(value: string): number | null {
  const channel = Number(value.trim());
  return Number.isInteger(channel) && channel >= 0 ? channel : null;
}

export function appSegmentationChannel(
  samples: AppAssaySampleRow[],
  sharedSegmentation = "",
): number {
  const shared = parseChannel(sharedSegmentation);
  if (shared != null) return shared;
  for (const row of samples) {
    const channel = parseChannel(row.segmentation);
    if (channel != null) return channel;
  }
  return 0;
}

function lastOrZero(values: readonly number[] | undefined): number {
  return values?.[Math.max(0, values.length - 1)] ?? 0;
}

function firstOrZero(values: readonly number[] | undefined): number {
  return values?.[0] ?? 0;
}

export type AppAlignFrameDefault = "first" | "last";

/** Killing and LNP binding start on the first frame. Every other assay starts on the last. */
export function appAlignFrameDefault(assayId: string | null | undefined): AppAlignFrameDefault {
  return assayId === ASSAY_TYPE.KILLING_DEATH_REPORTER ||
    assayId === ASSAY_TYPE.KILLING_ENGAGEMENT ||
    assayId === ASSAY_TYPE.LNP_BINDING
    ? "first"
    : "last";
}

export function defaultAppAlignTime(
  times: readonly number[] | undefined,
  frameDefault: AppAlignFrameDefault,
): number {
  return frameDefault === "first" ? firstOrZero(times) : lastOrZero(times);
}

export type AppAlignTimeOptions = {
  frameDefault?: AppAlignFrameDefault;
  /** Frame the user already chose for this position. Absent means the position is new. */
  rememberedTime?: number;
  /** Channel the user already chose for this position. Absent means the position is new. */
  rememberedChannel?: number;
  /** Z plane the user already chose for this position in Expert mode. Absent defaults to plane 0. */
  rememberedZ?: number;
};

/** A new position starts on channel 0. If the scan has no channel 0, use its first channel. */
export function defaultAppAlignChannel(channels: readonly number[] | undefined): number {
  if (channels == null || channels.length === 0 || channels.includes(0)) return 0;
  return firstOrZero(channels);
}

function lockedChannel(
  channels: readonly number[] | undefined,
  rememberedChannel: number | undefined,
): number {
  if (
    rememberedChannel != null &&
    (channels == null || channels.length === 0 || channels.includes(rememberedChannel))
  ) {
    return rememberedChannel;
  }
  return defaultAppAlignChannel(channels);
}

function lockedZ(zSlices: readonly number[] | undefined, rememberedZ: number | undefined): number {
  if (
    rememberedZ != null &&
    (zSlices == null || zSlices.length === 0 || zSlices.includes(rememberedZ))
  ) {
    return rememberedZ;
  }
  if (zSlices == null || zSlices.length === 0 || zSlices.includes(0)) return 0;
  return firstOrZero(zSlices);
}

/**
 * Channel, time, and Expert Z plane are remembered per position.
 * A position with no memory starts on channel 0, plane 0, and the assay's default frame.
 * Those defaults apply together, and only until the user chooses a value there.
 */
export function lockedAppSelection(
  scan: WorkspaceScan,
  current: FrameRequest,
  positionOptions: number[] = scan.positions,
  timeOptions?: AppAlignTimeOptions,
): FrameRequest {
  const position = positionOptions.includes(current.pos)
    ? current.pos
    : firstOrZero(positionOptions);
  const times = scan.times ?? [];
  const remembered = timeOptions?.rememberedTime;
  const time =
    remembered != null && (times.length === 0 || times.includes(remembered))
      ? remembered
      : defaultAppAlignTime(times, timeOptions?.frameDefault ?? "last");
  return {
    pos: position,
    channel: lockedChannel(scan.channels, timeOptions?.rememberedChannel),
    time,
    z: lockedZ(scan.zSlices, timeOptions?.rememberedZ),
  };
}

const alignFrameMemory = new Map<string, Map<number, number>>();
const alignChannelMemory = new Map<string, Map<number, number>>();
const alignZMemory = new Map<string, Map<number, number>>();

export function appAlignFrameMemoryKey(input: {
  workspacePath: string | null;
  source: AlignerSource | null;
  assayId: string | null;
}): string {
  return JSON.stringify([input.workspacePath ?? "", input.source, input.assayId ?? ""]);
}

export function recallAppAlignFrame(key: string, position: number): number | undefined {
  return alignFrameMemory.get(key)?.get(position);
}

export function rememberAppAlignFrame(key: string, position: number, time: number): void {
  let frames = alignFrameMemory.get(key);
  if (!frames) {
    frames = new Map();
    alignFrameMemory.set(key, frames);
  }
  frames.set(position, time);
}

export function recallAppAlignChannel(key: string, position: number): number | undefined {
  return alignChannelMemory.get(key)?.get(position);
}

export function rememberAppAlignChannel(key: string, position: number, channel: number): void {
  let channels = alignChannelMemory.get(key);
  if (!channels) {
    channels = new Map();
    alignChannelMemory.set(key, channels);
  }
  channels.set(position, channel);
}

export function recallAppAlignZ(key: string, position: number): number | undefined {
  return alignZMemory.get(key)?.get(position);
}

export function rememberAppAlignZ(key: string, position: number, z: number): void {
  let planes = alignZMemory.get(key);
  if (!planes) {
    planes = new Map();
    alignZMemory.set(key, planes);
  }
  planes.set(position, z);
}

export function clearAppAlignFrameMemory(): void {
  alignFrameMemory.clear();
  alignChannelMemory.clear();
  alignZMemory.clear();
}

/** Back is off on the first assay position. Next is off on the last. A position outside the list disables both. */
export function appAlignPositionNav(
  positions: readonly number[],
  currentPosition: number,
): { canGoBack: boolean; canGoNext: boolean } {
  const index = positions.indexOf(currentPosition);
  return {
    canGoBack: index > 0,
    canGoNext: index >= 0 && index < positions.length - 1,
  };
}

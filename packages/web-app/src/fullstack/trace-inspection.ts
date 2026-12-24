import { inferResultAssayKind } from "@lisca/analysis";
import { analysisFileUrl } from "./analysis-commands";
import {
  parseCropIndex,
  sampleOwnsPosition,
  TRACE_PREVIEW_BYTES,
  type AnalysisProgress,
  type RoiPosition,
} from "./types";

export type TraceFiles = {
  readonly channels: readonly { readonly channel: number; readonly path: string }[];
  readonly fit: string | null;
};

const normalize = (path: string) => path.replaceAll("\\", "/");

// Position folders and channel numbers in the *published* manifest are the
// assay writer's keys. Neither the order of samples nor a gallery title is a key.
export function publishedTraces(
  workspace: string,
  progress: AnalysisProgress | null,
  sample: string,
  pos: number,
): TraceFiles | null {
  if (
    progress?.status !== "completed" ||
    !progress.requestId?.trim() ||
    !progress.samplePositions ||
    !sampleOwnsPosition(progress.samplePositions, sample, pos) ||
    !sample ||
    /[\\/]/.test(sample) ||
    sample === "." ||
    sample === ".." ||
    inferResultAssayKind([...progress.resultFiles]) !== "transfection"
  )
    return null;
  const root = normalize(progress.publishedWorkspace ?? workspace).replace(/\/$/, "");
  const directory = root + "/analysis/Pos" + pos + "/";
  const plots = root + "/results/" + sample + "/";
  const channels = new Map<number, string>();
  let fit: string | null = null;
  let hasPlot = false;
  for (const file of progress.resultFiles) {
    const path = normalize(file.path);
    if (
      file.kind === "plot" &&
      (file.fileName === "traces.png" || file.fileName === "traces_shared_y.png") &&
      path === plots + file.fileName
    )
      hasPlot = true;
    if (!path.startsWith(directory)) continue;
    const name = path.slice(directory.length);
    if (name === "fit.csv") {
      if (fit !== null || file.kind !== "analysis" || file.fileName !== "Pos" + pos + "/" + name)
        return null;
      fit = file.path;
    } else if (name.startsWith("ch") && name.endsWith(".csv")) {
      const match = /^ch(0|[1-9]\d*)\.csv$/.exec(name);
      const channel = match ? parseCropIndex(match[1]!) : null;
      if (
        channel === null ||
        channels.has(channel) ||
        file.kind !== "traces" ||
        file.fileName !== "Pos" + pos + "/" + name
      )
        return null;
      channels.set(channel, file.path);
    }
  }
  if (!hasPlot || !channels.size) return null;
  return {
    channels: Array.from(channels, ([channel, path]) => ({ channel, path })).toSorted(
      (a, b) => a.channel - b.channel,
    ),
    fit,
  };
}

export const validTraceAxes = (position: RoiPosition, files: TraceFiles) =>
  position.zSlices.filter((z) => z === 0).length === 1 &&
  position.times.length > 0 &&
  position.times.length <= MAX_FRAMES &&
  position.times.every((time) => Number.isSafeInteger(time) && time >= 0) &&
  new Set(position.times).size === position.times.length &&
  files.channels.every(
    ({ channel }) => position.channels.filter((id) => id === channel).length === 1,
  );

export type Measurement = {
  readonly time: number;
  readonly area: number;
  readonly background: number;
  readonly sum: number;
  readonly corrected: number;
};

export type TraceFit =
  | { readonly status: "success"; readonly onset: number }
  | { readonly status: "failed" | "missing" | "ambiguous" };

export type TraceResult = { readonly points: readonly Measurement[]; readonly fit: TraceFit };

export const MAX_FRAMES = 4096;
const MAX_ROWS = 150_000;
const LIMIT =
  "This table exceeds the inspector limit. Open Result files in Expert mode for the full CSV.";
const BYTE_LIMIT =
  "This table exceeds the 4 MiB inspector limit. Open Result files in Expert mode for the full CSV.";
const INVALID =
  "The published table is incomplete or inconsistent. Open Result files in Expert mode to check the original CSV.";
const CHANGED = "Analysis changed. Refresh the results before inspecting this frame.";

function* lines(text: string) {
  if (text.length > TRACE_PREVIEW_BYTES) throw new Error(BYTE_LIMIT);
  let start = 0;
  let count = 0;
  while (start < text.length) {
    const next = text.indexOf("\n", start);
    const end = next < 0 ? text.length : next;
    if (end - start > 512 || count++ > MAX_ROWS) throw new Error(LIMIT);
    const line = text.slice(start, end).replace(/\r$/, "");
    if (!line) throw new Error(INVALID);
    yield line;
    start = end + 1;
  }
}

function index(text: string) {
  if (!/^(0|[1-9]\d*)$/.test(text)) throw new Error(INVALID);
  const number = Number(text);
  if (number > 4294967295) throw new Error(INVALID);
  return number;
}

function numeric(text: string) {
  if (!/^-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(text)) throw new Error(INVALID);
  const number = Number(text);
  if (!Number.isFinite(number)) throw new Error(INVALID);
  return number;
}

// The native traces writer sorts by (roi, t). The source label t is not a
// stack ordinal, and unsampled acquisition frames must never be filled in.
export function parseMeasurements(text: string, roi: number, times: readonly number[]) {
  const rows = lines(text);
  if (rows.next().value !== "roi,t,area,background,sum,corrected") throw new Error(INVALID);
  const points: Measurement[] = [];
  let previousRoi = -1;
  let previousTime = -1;
  for (const row of rows) {
    const fields = row.split(",");
    if (fields.length !== 6) throw new Error(INVALID);
    const id = index(fields[0]!);
    const time = index(fields[1]!);
    if (id < previousRoi || (id === previousRoi && time <= previousTime)) throw new Error(INVALID);
    previousRoi = id;
    previousTime = time;
    const area = index(fields[2]!);
    const background = numeric(fields[3]!);
    const sum = numeric(fields[4]!);
    const corrected = numeric(fields[5]!);
    if (background < 0 || sum < 0 || Math.abs(corrected) > Number.MAX_SAFE_INTEGER)
      throw new Error(INVALID);
    if (id !== roi) continue;
    if (points.length >= MAX_FRAMES) throw new Error(LIMIT);
    if (times[points.length] !== time) throw new Error(INVALID);
    points.push({ time, area, background, sum, corrected });
  }
  if (!points.length) throw new Error("No measurements were published for this ROI and channel.");
  if (points.length !== times.length) throw new Error(INVALID);
  return points;
}

// The native fitter omits the channel column when only one has fit tasks.
// If more than one trace CSV exists, a channel-less fit cannot be attributed.
export function parseTraceFit(
  text: string,
  roi: number,
  channel: number,
  multi: boolean,
): TraceFit {
  const rows = lines(text);
  const fields =
    "roi,baseline_intensity,onset_time,expression_rate,mrna_lifetime,protein_lifetime,success";
  const header = rows.next().value;
  const explicit = header === "channel," + fields;
  if (!explicit && header !== fields) throw new Error(INVALID);
  if (!explicit && multi) return { status: "ambiguous" };
  let match: TraceFit | undefined;
  for (const row of rows) {
    const values = row.split(",");
    const signal = explicit ? index(values.shift()!) : channel;
    if (values.length !== 7) throw new Error(INVALID);
    const id = index(values[0]!);
    const success = values[6];
    if (success !== "true" && success !== "false") throw new Error(INVALID);
    if (success === "true") {
      for (let i = 1; i < 6; i++) numeric(values[i]!);
    } else if (values.slice(1, 6).some((value) => value !== "")) throw new Error(INVALID);
    if (id !== roi || signal !== channel) continue;
    if (match) throw new Error(INVALID);
    match =
      success === "true" ? { status: "success", onset: numeric(values[2]!) } : { status: "failed" };
  }
  return match ?? { status: "missing" };
}

async function readTable(workspace: string, run: string, path: string, signal: AbortSignal) {
  const response = await fetch(analysisFileUrl(workspace, path, run) + "&inspect=trace", {
    signal,
    cache: "no-store",
    redirect: "error",
  });
  if (response.status === 409) throw new Error(CHANGED);
  if (response.status === 413) throw new Error(BYTE_LIMIT);
  if (response.status !== 200 || !response.body)
    throw new Error("Could not read the published CSV. Refresh the results.");
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let bytes = 0;
  let text = "";
  try {
    if (Number(response.headers.get("content-length")) > TRACE_PREVIEW_BYTES)
      throw new Error(BYTE_LIMIT);
    while (true) {
      // Read successively so a host that ignores the cap cannot grow the buffer.
      // eslint-disable-next-line no-await-in-loop
      const { done, value } = await reader.read();
      if (done) return text + decoder.decode();
      bytes += value.byteLength;
      if (bytes > TRACE_PREVIEW_BYTES) throw new Error(BYTE_LIMIT);
      text += decoder.decode(value, { stream: true });
    }
  } finally {
    await reader.cancel().catch(() => undefined);
  }
}

export async function readTrace(
  selected: {
    readonly workspace: string;
    readonly run: string;
    readonly roi: number;
    readonly channel: number;
    readonly path: string;
    readonly fit: string | null;
    readonly multi: boolean;
    readonly times: readonly number[];
  },
  signal: AbortSignal,
): Promise<TraceResult> {
  const { workspace, run, roi, channel, path, fit, multi, times } = selected;
  const points = parseMeasurements(await readTable(workspace, run, path, signal), roi, times);
  signal.throwIfAborted();
  const outcome =
    fit === null
      ? { status: "missing" as const }
      : parseTraceFit(await readTable(workspace, run, fit, signal), roi, channel, multi);
  signal.throwIfAborted();
  return { points, fit: outcome };
}

/**
 * Per-workspace ROI exclusions for Ibidi-style trace inspection: clicking a
 * suspicious trace, checking the cell, and dropping that ROI from summaries.
 *
 * Persisted by the host as JSON at `analysis/excluded-rois.json` inside the
 * workspace (see `EXCLUDED_ROIS_PATH`). Identity is Sample + Position + ROI:
 * ROI numbers are only unique within a Position, and Positions only map to a
 * Sample through `assay.json`, so all three are required.
 */

export const EXCLUDED_ROIS_PATH = "analysis/excluded-rois.json";

export interface ExcludedRoi {
  readonly sample: string;
  readonly pos: number;
  readonly roi: number;
  readonly reason?: string | undefined;
}

export interface ExcludedRoisDocument {
  readonly version: 1;
  readonly excluded: readonly ExcludedRoi[];
}

export const EMPTY_EXCLUDED_ROIS: ExcludedRoisDocument = { version: 1, excluded: [] };

export const excludedRoiKey = (entry: Pick<ExcludedRoi, "sample" | "pos" | "roi">): string =>
  `${entry.sample}|${entry.pos}|${entry.roi}`;

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;

const parseEntry = (value: unknown): ExcludedRoi | null => {
  if (!isRecord(value)) return null;
  const { sample, pos, roi, reason } = value;
  if (typeof sample !== "string" || sample.length === 0) return null;
  if (typeof pos !== "number" || !Number.isInteger(pos) || pos < 0) return null;
  if (typeof roi !== "number" || !Number.isInteger(roi) || roi < 0) return null;
  return {
    sample,
    pos,
    roi,
    ...(typeof reason === "string" && reason.length > 0 ? { reason } : {}),
  };
};

/** Tolerant parse: malformed entries are dropped, never thrown on. */
export function parseExcludedRois(value: unknown): ExcludedRoisDocument {
  if (!isRecord(value) || !Array.isArray(value.excluded)) return EMPTY_EXCLUDED_ROIS;
  const seen = new Set<string>();
  const excluded: ExcludedRoi[] = [];
  for (const raw of value.excluded) {
    const entry = parseEntry(raw);
    if (entry === null) continue;
    const key = excludedRoiKey(entry);
    if (seen.has(key)) continue;
    seen.add(key);
    excluded.push(entry);
  }
  return { version: 1, excluded };
}

export const serializeExcludedRois = (doc: ExcludedRoisDocument): string =>
  `${JSON.stringify({ version: 1, excluded: [...doc.excluded] }, null, 2)}\n`;

export function isRoiExcluded(
  doc: ExcludedRoisDocument,
  entry: Pick<ExcludedRoi, "sample" | "pos" | "roi">,
): boolean {
  const key = excludedRoiKey(entry);
  return doc.excluded.some((candidate) => excludedRoiKey(candidate) === key);
}

export function withRoiExcluded(
  doc: ExcludedRoisDocument,
  entry: ExcludedRoi,
): ExcludedRoisDocument {
  if (isRoiExcluded(doc, entry)) return doc;
  return { version: 1, excluded: [...doc.excluded, entry] };
}

export function withRoiIncluded(
  doc: ExcludedRoisDocument,
  entry: ExcludedRoi,
): ExcludedRoisDocument {
  const key = excludedRoiKey(entry);
  return {
    version: 1,
    excluded: doc.excluded.filter((candidate) => excludedRoiKey(candidate) !== key),
  };
}

/** Rows of a per-Position trace CSV (`roi` column) belonging to one Sample. */
export interface TraceRowRef {
  readonly sample: string;
  readonly pos: number;
  readonly roi: number;
}

/**
 * Post-filter for result tables: drop rows whose ROI is excluded. The native
 * pipeline hook (Rust `analysis::excluded_rois`) applies the same rule before
 * replots; this is the shared contract both sides test against.
 */
export function filterExcludedTraceRows<T extends TraceRowRef>(
  rows: readonly T[],
  doc: ExcludedRoisDocument,
): T[] {
  if (doc.excluded.length === 0) return [...rows];
  const keys = new Set(doc.excluded.map(excludedRoiKey));
  return rows.filter((row) => !keys.has(excludedRoiKey(row)));
}

/**
 * Plot PNGs are rendered by the sibling assay crates (Python/Rust), which own
 * the y limits. The per-sample `traces.png` already uses that sample's full
 * data range; `*_shared_y.png` shares one (percentile-clipped) scale across
 * samples. The gallery's "Unclipped y" toggle therefore prefers the per-sample
 * files. Sibling follow-up: emit an explicit `*_full_y.png` variant instead of
 * relying on this naming split.
 */
export const UNCLIPPED_Y_NOTE =
  "Per-sample plots use the full data range. Shared-y plots share one percentile-clipped scale across samples; switch Unclipped y on to hide them.";

export const isSharedYPlot = (fileName: string): boolean => fileName.includes("_shared_y");

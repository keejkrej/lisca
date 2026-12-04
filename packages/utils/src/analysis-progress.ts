/**
 * The runtime reports analysis progress as a percentage in `0..=100`.
 *
 * Display code used to scale it again, showing 5000% for a raw 50. Keep the
 * report source in percent and clamp only for presentation.
 */
export function clampAnalysisPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(100, Math.max(0, value));
}

/** Bar fraction (`0..=1`) for a runtime percentage. */
export function analysisBarFraction(value: number): number {
  return clampAnalysisPercent(value) / 100;
}

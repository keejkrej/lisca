import type { ResultPlotSection } from "../../shared/sections";

export type KillingPlotSpec = {
  fileName: string;
  title: string;
  section: ResultPlotSection;
};

/** PNG artifacts written by the death-reporter plot stage, in display order. */
export const KILLING_PLOTS: readonly KillingPlotSpec[] = [
  { fileName: "traces.png", title: "Fluorescence traces", section: "traces" },
  {
    fileName: "traces_shared_y.png",
    title: "Fluorescence traces (shared y)",
    section: "traces",
  },
  { fileName: "traces_summary.png", title: "Mean fluorescence", section: "traces-summary" },
  {
    fileName: "traces_summary_shared_y.png",
    title: "Mean fluorescence (shared y)",
    section: "traces-summary",
  },
  {
    fileName: "survival_curve.png",
    title: "Survival curve (% viable)",
    section: "viability",
  },
  {
    fileName: "kill_curve.png",
    title: "Viable cell count",
    section: "viability",
  },
  {
    fileName: "death_times.png",
    title: "Death time distribution",
    section: "viability",
  },
  {
    fileName: "pi_threshold_curve.png",
    title: "PI threshold dead/alive counts",
    section: "viability",
  },
] as const;

/** PNG artifacts for fluorescent engagement. Names stay off the death-reporter `traces.png`. */
export const ENGAGEMENT_PLOTS: readonly KillingPlotSpec[] = [
  { fileName: "engagement_traces.png", title: "Engager traces", section: "traces" },
  {
    fileName: "engagement_traces_shared_y.png",
    title: "Engager traces (shared y)",
    section: "traces",
  },
  {
    fileName: "engagement_traces_summary.png",
    title: "Mean engagers",
    section: "traces-summary",
  },
  {
    fileName: "engagement_traces_summary_shared_y.png",
    title: "Mean engagers (shared y)",
    section: "traces-summary",
  },
] as const;

import type { ResultPlotSection } from "../../shared/sections";

export type BindingPlotSpec = {
  fileName: string;
  title: string;
  section: ResultPlotSection;
};

/** PNG artifacts written by the LNP-binding plot stage, in display order. */
export const BINDING_PLOTS: readonly BindingPlotSpec[] = [
  { fileName: "binding_traces.png", title: "Spot-count traces", section: "traces" },
  {
    fileName: "binding_traces_shared_y.png",
    title: "Spot-count traces (shared y)",
    section: "traces",
  },
  {
    fileName: "binding_intensity_traces.png",
    title: "Summed spot intensity",
    section: "traces",
  },
  {
    fileName: "binding_intensity_traces_shared_y.png",
    title: "Summed spot intensity (shared y)",
    section: "traces",
  },
  {
    fileName: "binding_traces_summary.png",
    title: "Spot count summary",
    section: "traces-summary",
  },
  {
    fileName: "binding_traces_summary_shared_y.png",
    title: "Spot count summary (shared y)",
    section: "traces-summary",
  },
  {
    fileName: "binding_intensity_traces_summary.png",
    title: "Summed spot intensity summary",
    section: "traces-summary",
  },
  {
    fileName: "binding_intensity_traces_summary_shared_y.png",
    title: "Summed spot intensity summary (shared y)",
    section: "traces-summary",
  },
] as const;

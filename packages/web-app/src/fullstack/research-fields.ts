import { ASSAY_TYPE, type AppAssayId } from "@lisca/client/app/assay-document";

export type ResearchFieldId = "lnp-delivery" | "cell-killing";

export type ResearchFieldGuide = {
  readonly id: ResearchFieldId;
  readonly label: string;
  /** One-line Assay-stage chip copy. */
  readonly lead: string;
  readonly question: string;
  readonly experiment: string;
  readonly background: string;
  readonly assays: readonly AppAssayId[];
};

export const RESEARCH_FIELDS = [
  {
    id: "lnp-delivery",
    label: "Transfection and binding",
    lead: "Follow reporter fluorescence or count fluorescent particle spots.",
    question:
      "When does the reporter signal rise in each region? How do particle counts and brightness change over time?",
    experiment:
      "Choose Transfection for a reporter time series or LNP binding for fluorescent lipid nanoparticles. Each retained micropattern defines one region of interest (ROI) across frames.",
    background:
      "A slow rise across a field can hide rapid responses that start at different times. Check the images before interpreting a region as one cell.",
    assays: [ASSAY_TYPE.TRANSFECTION, ASSAY_TYPE.LNP_BINDING],
  },
  {
    id: "cell-killing",
    label: "Cell killing",
    lead: "Cytotoxicity and immune-engager readouts on micropattern arrays.",
    question:
      "When does each target cell die, and how often do engagers actually contact that cell — again per pattern, not as a population mean?",
    experiment:
      "Grow tumour or reporter cells on the micropattern array, add a death dye (for example propidium iodide) and/or fluorescent effector cells, then record a time-lapse that covers the killing window. LiSCA reads the same ND2/CZI/folder layouts used for delivery work.",
    background:
      "Kill curves from bulk assays hide whether death is synchronized, delayed, or limited to a few islands. Single-pattern traces and engagement counts show which contacts precede death and which conditions leave survivors.",
    assays: [ASSAY_TYPE.KILLING_DEATH_REPORTER, ASSAY_TYPE.KILLING_ENGAGEMENT],
  },
] as const satisfies readonly ResearchFieldGuide[];

export type AssayGuide = {
  readonly title: string;
  readonly readout: string;
  /** Short line for Assay-stage cards. */
  readonly summary: string;
  readonly question: string;
  readonly experiment: string;
  readonly background: string;
  readonly measures: string;
  readonly outputs: string;
};

/** Product copy shared by Assay cards and the onboarding explain step. */
export const ASSAY_GUIDE = {
  [ASSAY_TYPE.TRANSFECTION]: {
    title: "Transfection",
    readout: "Reporter fluorescence",
    summary: "Measure when the reporter signal rises and how fast.",
    question:
      "After mRNA transfection, when does reporter fluorescence start to rise in each region, and how steep is the rise?",
    experiment:
      "In Metadata, select the reporter channel and frame interval. For segmentation, choose the phase-contrast channel.",
    background:
      "Onset estimates when reporter fluorescence begins to rise. It cannot establish when RNA reached the cytosol.",
    measures:
      "With segmentation on, each frame gives a mask area and background-corrected fluorescence for each ROI.",
    outputs:
      "Fits estimate reporter onset and initial rate. If the fit fails, the measured trace remains available.",
  },
  [ASSAY_TYPE.LNP_BINDING]: {
    title: "LNP binding",
    readout: "Fluorescent spots",
    summary: "Track spot counts and summed intensity in each region.",
    question:
      "How do spot counts and summed intensity change in each ROI? A spot alone cannot establish particle uptake.",
    experiment:
      "In Metadata, select the particle fluorescence channel as the first signal and set the frame interval.",
    background:
      "The whole ROI can include exposed substrate. Inspect the corresponding images to see where the spots appear.",
    measures: "Each ROI and frame has a spot count and a sum of fitted spot intensities.",
    outputs: "Open Traces in Analysis to compare counts and summed intensity across samples.",
  },
  [ASSAY_TYPE.KILLING_DEATH_REPORTER]: {
    title: "Killing (death reporter)",
    readout: "Cytotoxicity timeseries",
    summary: "Track propidium iodide uptake to call death times and survival.",
    question:
      "At what time does each patterned cell lose membrane integrity, and what fraction of the array is still alive as the assay progresses?",
    experiment:
      "Include a PI (or similar death-reporter) fluorescence channel on a fixed interval (often ~5 min). LiSCA treats each crop as one cell and builds a corrected intensity trace without requiring segmentation.",
    background:
      "PI enters only when membranes fail, so a sustained rise marks death. Calling that step per ROI yields survival and kill curves that still preserve single-cell death times instead of one blended well signal.",
    measures:
      "Background-corrected PI traces feed an automatic sustained-step death detector, or a manual intensity threshold you set in Metadata and re-run in Analysis.",
    outputs:
      "Death times, survival and kill curves, threshold curves when used, and per-sample viability workbooks.",
  },
  [ASSAY_TYPE.KILLING_ENGAGEMENT]: {
    title: "Killing (engagement)",
    readout: "Engager counts",
    summary: "Measure how many T cells are present and how many touch a tumour cell.",
    question:
      "How many effector cells visit each tumour island, and how many of those contacts count as an engagement?",
    experiment:
      "Image brightfield (or another channel) to outline the tumour cell and a fluorescence channel for effectors (for example labelled T cells). Metadata maps those channels and the frame interval.",
    background:
      "Killing often requires physical contact. Counting effectors and membrane-touching engagements per pattern links contact frequency to later death in the death-reporter assay on the same Workspace layout.",
    measures:
      "Otsu tumour masks plus robust fluorescence thresholds and watershed splitting produce per-frame t_cells, engagements, and tumor_cells for every ROI.",
    outputs: "Engagement tables, summaries, and trace plots per sample for contact kinetics.",
  },
} as const satisfies Record<AppAssayId, AssayGuide>;

/** Keep the manuscript link hidden until a public version is available. */
export const COMPANION_PAPER = {
  title: "LiSCA companion manuscript",
  venue: "bioRxiv",
  status: "in-preparation" as const,
  url: null as string | null,
  question: "Which images explain a sudden change in a trace?",
  background:
    "Position and ROI identify the image stack. Frame, channel and focal plane identify the image to inspect.",
  note: "The manuscript explains how to check a measurement against its images. For now, report the LiSCA version and cite the relevant method papers in the user manual.",
} as const;

export function fieldForAssay(assayId: AppAssayId): (typeof RESEARCH_FIELDS)[number] {
  return (
    RESEARCH_FIELDS.find((field) => field.assays.some((assay) => assay === assayId)) ??
    RESEARCH_FIELDS[0]
  );
}

export function assaysForField(fieldId: ResearchFieldId): readonly AppAssayId[] {
  return RESEARCH_FIELDS.find((field) => field.id === fieldId)?.assays ?? RESEARCH_FIELDS[0].assays;
}

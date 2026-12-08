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
    label: "LNP delivery",
    lead: "RNA and lipid nanoparticle delivery on micropattern arrays.",
    question:
      "How fast does an mRNA payload enter a cell, how strongly does it express, and how long does that expression last — cell by cell, not as a well average?",
    experiment:
      "Seed cells on a micropattern array so each island holds roughly one cell. Deliver lipid nanoparticles (LNPs) carrying mRNA (or fluorescent particles), then acquire a multi-hour fluorescence time-lapse (ND2, CZI, or an image folder) with a phase or brightfield channel plus one or more fluorescence channels.",
    background:
      "Bulk plate readers collapse thousands of cells into one curve, so early onset, non-responders, and short-lived expression disappear. LiSCA keeps every pattern as its own ROI so you can compare formulations, doses, and timings on true single-cell kinetics and binding events.",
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
    title: "LNP transfection",
    readout: "Gene expression timeseries",
    summary: "Follow reporter fluorescence after mRNA delivery, one pattern at a time.",
    question:
      "After LNP–mRNA delivery, when does reporter expression start in each cell, how steep is the rise, and how quickly does the mRNA signal decay?",
    experiment:
      "Image a phase-contrast (or similar) channel for cell outlines and a fluorescence reporter channel on a fixed interval (often ~10 min). One Workspace holds the acquisition; samples group positions that share a formulation or dose.",
    background:
      "Translation onset and mRNA lifetime differ across cells even under the same dose. Fitting each ROI’s corrected fluorescence rise recovers onset time, expression rate, and mRNA half-life without averaging away non-expressers.",
    measures:
      "LiSCA segments (or optionally skips segmentation), subtracts local background, builds a corrected trace per ROI, and fits usable rises for onset, rate, mRNA half-life, and baseline.",
    outputs:
      "Per-cell kinetic parameters, corrected traces, and sample-level expression summaries and plots you can cite beside the method papers.",
  },
  [ASSAY_TYPE.LNP_BINDING]: {
    title: "LNP binding",
    readout: "Nanoparticle binding over time",
    summary: "Count fluorescent particles binding to each cell across the time-lapse.",
    question:
      "How many fluorescent nanoparticles attach to each cell over time, and when do new binding events appear?",
    experiment:
      "Acquire a fluorescence channel where particles are bright against the cell, typically at a short interval (often ~1 min). Patterns stay registered so each ROI is the same island across frames.",
    background:
      "Binding precedes productive delivery. Counting spots per pattern separates formulations that never dock from those that bind but express poorly, which a bulk intensity curve cannot do.",
    measures:
      "Picasso-style net-gradient detection plus 2D Gaussian fits give spot_count, intensity_sum, and cumulative new binders (spots far enough from earlier ones) per ROI and frame.",
    outputs:
      "Spot tables, binding summaries, and per-sample binding plots ready for formulation comparison.",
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

/**
 * LiSCA companion paper. Keep `url` null until the bioRxiv preprint is public;
 * onboarding then shows the in-preparation state instead of a dead link.
 */
export const COMPANION_PAPER = {
  title: "LiSCA: live-cell single-cell analysis on micropattern arrays",
  venue: "bioRxiv",
  status: "in-preparation" as const,
  url: null as string | null,
  question:
    "How do you turn a micropattern time-lapse into citable, per-cell measurements that another lab can reproduce?",
  background:
    "The companion paper is the archival description of the LiSCA Workspace, stages, and assay readouts. Until the preprint is public, cite the assay method papers from the user manual and report the LiSCA version you ran.",
  note: "A citable LiSCA companion preprint is in preparation on bioRxiv. This step will link it as soon as a DOI or bioRxiv URL is available.",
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

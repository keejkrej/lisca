/** Streamlined graphical onboarding: field → assays (with readout details) → companion paper. */
export const ONBOARDING_STEPS = ["field", "assays", "paper"] as const;
export type OnboardingStep = (typeof ONBOARDING_STEPS)[number];

export const ONBOARDING_STEP_LABELS: Record<OnboardingStep, string> = {
  field: "Field",
  assays: "Assays",
  paper: "Paper",
};

export const ONBOARDING_STORAGE_KEY = "lisca-onboarding-completed-v2";

export const ONBOARDING_WORKFLOW = [
  {
    number: "I",
    title: "Assay",
    body: "Name the biological question and pick the matching LiSCA workflow (transfection, binding, death reporter, or engagement).",
  },
  {
    number: "II",
    title: "Metadata",
    body: "Point LiSCA at the ND2, CZI, or image folder, set the frame interval, map segmentation and signal channels, and group positions into samples.",
  },
  {
    number: "III",
    title: "Align",
    body: "Fit the micropattern lattice on each position, turn off empty or double-occupied islands, then crop one ROI stack per kept pattern.",
  },
  {
    number: "IV",
    title: "Annotate",
    body: "Optionally review ROI frames and edit masks or labels when the automatic segmentation is not enough for your readout.",
  },
  {
    number: "V",
    title: "Analysis",
    body: "Run the assay kernel across every cropped ROI and open the per-cell traces, tables, and summary plots that answer the question from Assay.",
  },
] as const;

export function isOnboardingStep(value: string | undefined | null): value is OnboardingStep {
  return ONBOARDING_STEPS.some((step) => step === value);
}

let sessionFallbackCompleted = false;

export function readOnboardingCompleted(): boolean {
  if (typeof localStorage !== "undefined") {
    try {
      if (localStorage.getItem(ONBOARDING_STORAGE_KEY) === "1") return true;
    } catch {
      return sessionFallbackCompleted;
    }
  }
  return sessionFallbackCompleted;
}

export function writeOnboardingCompleted(completed = true): void {
  sessionFallbackCompleted = completed;
  if (typeof localStorage === "undefined") return;
  try {
    if (completed) localStorage.setItem(ONBOARDING_STORAGE_KEY, "1");
    else localStorage.removeItem(ONBOARDING_STORAGE_KEY);
    sessionFallbackCompleted = false;
  } catch {
    // private mode / blocked storage — keep in-memory completion for this session
  }
}

export function nextOnboardingStep(step: OnboardingStep): OnboardingStep | null {
  const index = ONBOARDING_STEPS.indexOf(step);
  return ONBOARDING_STEPS[index + 1] ?? null;
}

export function previousOnboardingStep(step: OnboardingStep): OnboardingStep | null {
  const index = ONBOARDING_STEPS.indexOf(step);
  return index > 0 ? (ONBOARDING_STEPS[index - 1] ?? null) : null;
}

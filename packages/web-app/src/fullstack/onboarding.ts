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
    body: "Choose an assay and click New. To resume an existing workspace, click Open.",
  },
  {
    number: "II",
    title: "Metadata",
    body: "Choose the image source and workspace. Set the frame interval, channels and sample positions, then click Save.",
  },
  {
    number: "III",
    title: "Align",
    body: "Check the grid at each position. Use Edit to exclude empty or crowded sites. Click Save at each position, then Crop.",
  },
  {
    number: "IV",
    title: "Annotate",
    body: "Use Channel and Frame to check a region. Next changes the ROI. Save any edits, then click Analyze.",
  },
  {
    number: "V",
    title: "Analysis",
    body: "In Traces, click Inspect sample traces. Enter Position and ROI, then open the crop in Annotate to check the images.",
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

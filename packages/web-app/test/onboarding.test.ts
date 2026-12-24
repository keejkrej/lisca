import { afterEach, describe, expect, it, vi } from "vitest";

import {
  ONBOARDING_STORAGE_KEY,
  ONBOARDING_STEPS,
  ONBOARDING_WORKFLOW,
  isOnboardingStep,
  nextOnboardingStep,
  previousOnboardingStep,
  readOnboardingCompleted,
  writeOnboardingCompleted,
} from "../src/fullstack/onboarding";
import { ASSAY_VISUALS } from "../src/fullstack/components/assay-graphics";
import {
  ASSAY_GUIDE,
  COMPANION_PAPER,
  RESEARCH_FIELDS,
  assaysForField,
  fieldForAssay,
} from "../src/fullstack/research-fields";
import { ASSAY_CHOICE_LABEL } from "@lisca/client/app-assay-json";
import { ASSAY_TYPE } from "@lisca/client/app/assay-document";

describe("onboarding helpers", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    writeOnboardingCompleted(false);
    localStorage.removeItem(ONBOARDING_STORAGE_KEY);
  });

  it("walks field → assays → paper", () => {
    expect(ONBOARDING_STEPS).toEqual(["field", "assays", "paper"]);
    expect(nextOnboardingStep("field")).toBe("assays");
    expect(nextOnboardingStep("assays")).toBe("paper");
    expect(nextOnboardingStep("paper")).toBeNull();
    expect(previousOnboardingStep("field")).toBeNull();
    expect(previousOnboardingStep("paper")).toBe("assays");
  });

  it("recognizes step ids", () => {
    expect(isOnboardingStep("field")).toBe(true);
    expect(isOnboardingStep("welcome")).toBe(false);
    expect(isOnboardingStep(undefined)).toBe(false);
  });

  it("persists completion in localStorage", () => {
    expect(readOnboardingCompleted()).toBe(false);
    writeOnboardingCompleted(true);
    expect(localStorage.getItem(ONBOARDING_STORAGE_KEY)).toBe("1");
    expect(readOnboardingCompleted()).toBe(true);
    writeOnboardingCompleted(false);
    expect(readOnboardingCompleted()).toBe(false);
  });

  it("remembers completion in memory when localStorage writes throw", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("QuotaExceededError");
    });
    expect(readOnboardingCompleted()).toBe(false);
    writeOnboardingCompleted(true);
    expect(readOnboardingCompleted()).toBe(true);
  });
});

describe("research field catalog", () => {
  it("keeps two fields with the Assay-stage workflows", () => {
    expect(RESEARCH_FIELDS.map((field) => field.id)).toEqual(["lnp-delivery", "cell-killing"]);
    expect(assaysForField("lnp-delivery")).toEqual([
      ASSAY_TYPE.TRANSFECTION,
      ASSAY_TYPE.LNP_BINDING,
    ]);
    expect(assaysForField("cell-killing")).toEqual([
      ASSAY_TYPE.KILLING_DEATH_REPORTER,
      ASSAY_TYPE.KILLING_ENGAGEMENT,
    ]);
    expect(fieldForAssay(ASSAY_TYPE.LNP_BINDING).id).toBe("lnp-delivery");
    expect(ASSAY_GUIDE[ASSAY_TYPE.TRANSFECTION].title).toBe("Transfection");
    for (const assay of RESEARCH_FIELDS[0].assays) {
      expect(ASSAY_GUIDE[assay].title).toBe(ASSAY_CHOICE_LABEL[assay]);
    }
  });

  it("distinguishes measured signals, fitted parameters and the manuscript example", () => {
    const reporter = ASSAY_GUIDE[ASSAY_TYPE.TRANSFECTION];
    expect(reporter.measures).toMatch(/area.*corrected fluorescence/i);
    expect(reporter.outputs).toMatch(/onset.*initial (rate|slope)/i);
    expect(RESEARCH_FIELDS[0].question).not.toMatch(/enter|release/i);
    const binding = ASSAY_GUIDE[ASSAY_TYPE.LNP_BINDING];
    expect(binding.measures).toMatch(/sum.*fitted spot intensities/i);
    expect(ASSAY_VISUALS[ASSAY_TYPE.LNP_BINDING].plotCaption).toMatch(
      /manuscript.*mean.*spot cent/i,
    );
  });

  it("starts analysis in Annotate and uses the inspector to return to a crop", () => {
    expect(ONBOARDING_WORKFLOW.find((step) => step.title === "Annotate")?.body).toContain(
      "Analyze",
    );
    expect(ONBOARDING_WORKFLOW.find((step) => step.title === "Analysis")?.body).toMatch(
      /Inspect sample traces.*Position.*ROI.*Annotate/,
    );
  });

  it("keeps the manuscript offline while it is in preparation", () => {
    expect(COMPANION_PAPER.url).toBeNull();
    expect(COMPANION_PAPER.status).toBe("in-preparation");
    expect(COMPANION_PAPER.title).toBe("LiSCA companion manuscript");
    expect(COMPANION_PAPER.note).not.toMatch(/bioRxiv|forthcoming/);
    expect(COMPANION_PAPER.question.length).toBeGreaterThan(40);
    expect(ASSAY_GUIDE[ASSAY_TYPE.TRANSFECTION].question).toMatch(/mRNA|expression/i);
    expect(RESEARCH_FIELDS[0].experiment).toMatch(/micropattern|time-lapse/i);
  });
});

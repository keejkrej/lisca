import { describe, expect, it } from "vitest";

import { onboardingUrl, parseOnboardingArgs } from "./dev-onboarding.ts";

describe("dev-onboarding", () => {
  it("defaults to the field preview on the loopback fullstack port", () => {
    expect(parseOnboardingArgs([])).toEqual({
      ok: true,
      step: "field",
      port: 18767,
      build: true,
    });
    expect(onboardingUrl(18767, "field")).toBe("http://127.0.0.1:18767/onboarding?preview=field");
  });

  it("parses step, port, and no-build switches", () => {
    expect(parseOnboardingArgs(["--step", "paper", "--port", "18867", "--no-build"])).toEqual({
      ok: true,
      step: "paper",
      port: 18867,
      build: false,
    });
  });

  it("rejects unknown steps", () => {
    expect(parseOnboardingArgs(["--step", "welcome"])).toEqual({
      ok: false,
      help: false,
      error: "Unknown step 'welcome'. Use field | assays | paper.",
    });
  });
});

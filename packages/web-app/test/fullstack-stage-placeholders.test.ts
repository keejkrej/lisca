import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApi } from "../src/fullstack/api";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import { fakeFullstackApi, sampleWorkspacePath } from "../src/fullstack/testing/fake-api";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it } from "vite-plus/test";

describe("workflow stages without an open assay", () => {
  for (const stage of ["align", "annotate", "analysis"]) {
    it(`keeps the ${stage} controls and directs setup to Metadata`, async () => {
      const fake = fakeFullstackApi();
      await Effect.runPromise(
        Effect.gen(function* () {
          const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
            budget: "2 seconds",
          });
          const rail = () => page.document.querySelector('aside[aria-label="Right panel"]')!;
          expect(page.document.body.textContent).toContain("No assay loaded");
          const action = () =>
            Array.from(page.document.querySelectorAll<HTMLButtonElement>("main button")).find(
              (button) => button.textContent?.trim() === "Go to Metadata",
            );
          expect(action()).toBeDefined();
          expect(rail().textContent).toContain("Action");
          expect(rail().textContent).not.toMatch(
            /Open workspace|Browse|Source path|Start analysis|Refresh results/,
          );
          if (stage === "analysis") {
            expect(rail().textContent).toContain("Save PDF");
          } else {
            expect(rail().querySelector("fieldset[disabled]")).not.toBeNull();
            expect(rail().textContent).toContain("Navigation");
            expect(rail().textContent).toContain("Contrast");
            expect(rail().textContent).toContain(stage === "align" ? "Crop" : "Analyze");
            expect(rail().textContent).not.toMatch(/Position|Geometry|Drift|Brush/);
            page.document.querySelector<HTMLButtonElement>('[aria-label="Expert mode"]')!.click();
            yield* TestHost.settle;
            expect(rail().textContent).toContain("Position");
            expect(rail().textContent).toContain(stage === "align" ? "Drift" : "ROI");
          }
          action()!.click();
          yield* TestHost.settle;
          expect(page.document.querySelector('[data-testid="metadata-editor"]')).not.toBeNull();
          expect(rail().textContent).toContain("Save");
          expect(rail().textContent).not.toContain("Next");
        }).pipe(
          Effect.scoped,
          Effect.provide(
            Layer.mergeAll(
              fake.layer,
              Router.memory({ routes: FullstackRoute, url: `/${stage}` }),
              TestHost.layer(),
              TestClock.layer(),
            ),
          ),
        ),
      );
    });
  }
});

it("keeps the open assay when following missing plots and missing crops back to Align", async () => {
  const fake = fakeFullstackApi();
  const apiLayer = Layer.effect(
    FullstackApi,
    FullstackApi.pipe(
      Effect.map((api) =>
        FullstackApi.of({
          ...api,
          scanRoiWorkspace: () => Effect.succeed({ version: 1, positions: [] }),
        }),
      ),
    ),
  ).pipe(Layer.provide(fake.layer));
  await Effect.runPromise(
    Effect.gen(function* () {
      const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), { budget: "3 seconds" });
      const button = (label: string) =>
        Array.from(page.document.querySelectorAll<HTMLButtonElement>("button")).find(
          (element) => element.textContent?.trim() === label,
        )!;
      expect(page.document.body.textContent).toContain("No plots yet");
      expect(button("Save PDF").disabled).toBe(true);
      button("Go to Annotate").click();
      yield* TestHost.settle;
      expect(page.document.body.textContent).toContain("No cropped ROIs");
      expect(button("Analyze").disabled).toBe(true);
      button("Go to Align").click();
      yield* TestHost.settle;
      expect(page.document.querySelector('[data-testid="align-status"]')?.textContent).toBe(
        "Frame loaded.",
      );
      expect(fake.analysisRuns).toHaveLength(0);
    }).pipe(
      Effect.scoped,
      Effect.provide(
        Layer.mergeAll(
          apiLayer,
          Router.memory({
            routes: FullstackRoute,
            url: `/analysis?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
          }),
          TestHost.layer(),
          TestClock.layer(),
        ),
      ),
    ),
  );
});

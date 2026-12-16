import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import { FullstackApi } from "../src/fullstack/api";
import { fakeFullstackApi, sampleWorkspacePath } from "../src/fullstack/testing/fake-api";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it } from "vite-plus/test";

const url = `/analysis?workspace=${encodeURIComponent(sampleWorkspacePath)}`;

describe("fullstack Analysis SSR -> hydration", () => {
  it("renders released plot sections and opens guarded files outside product routing", async () => {
    const fake = fakeFullstackApi();
    const plotPath = `${sampleWorkspacePath}/results/sample A/traces.png`;
    const aucPath = `${sampleWorkspacePath}/results/auc.png`;
    const apiLayer = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            analysisManifest: (workspacePath) =>
              api.analysisManifest(workspacePath).pipe(
                Effect.map((manifest) => ({
                  ...manifest,
                  files: [
                    ...manifest.files,
                    { fileName: "traces.png", kind: "plot", path: plotPath },
                    { fileName: "auc.png", kind: "plot", path: aucPath },
                  ],
                })),
              ),
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));

    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        const plotUrl = `/api/files?workspace=${encodeURIComponent(sampleWorkspacePath)}&path=${encodeURIComponent(plotPath)}`;
        expect(
          page.document.querySelector('[data-testid="analysis-gallery"] img')?.getAttribute("src"),
        ).toBe(plotUrl);
        const fileLink = page.document
          .querySelector('[data-testid="analysis-gallery"] img')
          ?.closest("a");
        expect(fileLink?.getAttribute("href")).toBe(plotUrl);
        expect(fileLink?.getAttribute("target")).toBe("_blank");

        const auc = page.document.querySelector<HTMLButtonElement>(
          'button[data-plot-section="auc"]',
        );
        expect(auc).not.toBeNull();
        auc?.click();
        yield* TestHost.settle;
        expect(
          page.document.querySelector('[data-testid="analysis-gallery"] img')?.getAttribute("src"),
        ).toContain(encodeURIComponent(aucPath));
        expect(
          page.document
            .querySelector('button[data-plot-section="auc"]')
            ?.getAttribute("aria-pressed"),
        ).toBe("true");
      }).pipe(
        Effect.scoped,
        Effect.provide(
          Layer.mergeAll(
            apiLayer,
            Router.memory({ routes: FullstackRoute, url }),
            TestHost.layer(),
            TestClock.layer(),
          ),
        ),
      ),
    );
  });

  it("starts exactly one run from Annotate and opens the results", async () => {
    const fake = fakeFullstackApi();
    const finishedPlot = `${sampleWorkspacePath}/results/sample A/traces.png`;
    const apiLayer = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            analysisLatest: (workspacePath) =>
              api.analysisLatest(workspacePath).pipe(
                Effect.map((progress) =>
                  progress === null
                    ? null
                    : {
                        ...progress,
                        resultFiles: [
                          {
                            kind: "plot",
                            fileName: "traces.png",
                            path: finishedPlot,
                          },
                        ],
                      },
                ),
              ),
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));
    await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        yield* TestHost.settle;
        const analyze = Array.from(server.document.querySelectorAll("button")).find(
          (button) => button.textContent?.trim() === "Analyze",
        );
        expect(analyze).toBeDefined();
        analyze!.click();
        yield* TestHost.settle;
        expect(server.document.body.textContent).not.toContain("Start analysis");
        expect(
          server.document
            .querySelector('[data-testid="analysis-gallery"] img')
            ?.getAttribute("src"),
        ).toContain(encodeURIComponent(finishedPlot));
      }).pipe(
        Effect.scoped,
        Effect.provide(
          Layer.mergeAll(
            apiLayer,
            Router.memory({ routes: FullstackRoute, url: url.replace("/analysis", "/annotate") }),
            TestHost.layer(),
            TestClock.layer(),
          ),
        ),
      ),
    );
    expect(fake.analysisRuns).toHaveLength(1);
    expect(fake.analysisRuns[0]?.workspacePath).toBe(sampleWorkspacePath);
  });

  it("excludes an ROI from the traces inspector and persists it", async () => {
    const fake = fakeFullstackApi();
    const plotPath = `${sampleWorkspacePath}/results/sample A/traces.png`;
    const apiLayer = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            analysisManifest: (workspacePath) =>
              api.analysisManifest(workspacePath).pipe(
                Effect.map((manifest) => ({
                  ...manifest,
                  files: [
                    ...manifest.files,
                    { fileName: "traces.png", kind: "plot", path: plotPath },
                  ],
                })),
              ),
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));

    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        expect(page.document.querySelector('[data-testid="traces-inspector"]')).toBeNull();
        page.document.querySelector<HTMLButtonElement>('[data-testid="inspect-sample"]')!.click();
        yield* TestHost.settle;
        const inspector = page.document.querySelector('[data-testid="traces-inspector"]');
        expect(inspector).not.toBeNull();
        expect(inspector?.textContent).toContain("No ROIs excluded.");
        const toggle = page.document.querySelector<HTMLButtonElement>(
          '[data-testid="toggle-roi-exclusion"]',
        );
        expect(toggle).not.toBeNull();
        toggle?.click();
        yield* TestHost.settle;
        expect(fake.excludedRoisSaves).toHaveLength(1);
        expect(fake.excludedRois().excluded).toEqual([{ sample: "sample A", pos: 0, roi: 0 }]);
        expect(
          page.document.querySelector('[data-testid="traces-inspector"]')?.textContent,
        ).toContain("sample A · Pos0 · ROI 0");
      }).pipe(
        Effect.scoped,
        Effect.provide(
          Layer.mergeAll(
            apiLayer,
            Router.memory({ routes: FullstackRoute, url }),
            TestHost.layer(),
            TestClock.layer(),
          ),
        ),
      ),
    );
  });

  it("renders a raw 50 percent runtime value as 50%, not 5000%, with a 0.5 bar", async () => {
    const fake = fakeFullstackApi({ analysisProgress: 50 });
    const running = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            analysisLatest: (workspace) =>
              api
                .analysisLatest(workspace)
                .pipe(
                  Effect.map((progress) =>
                    progress === null ? null : { ...progress, status: "running" as const },
                  ),
                ),
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));
    await Effect.runPromise(
      FullstackApi.pipe(
        Effect.flatMap((api) => api.startAnalysis(sampleWorkspacePath, "ongoing")),
        Effect.provide(fake.layer),
      ),
    );
    await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        expect(server.document.body.textContent).not.toContain("Start analysis");
        expect(server.document.body.textContent).not.toContain("No plots yet");
        expect(server.document.body.innerHTML).toContain("50%");
        expect(server.document.body.innerHTML).not.toContain("5000%");
        const bar = server.document.querySelector("progress");
        expect(bar).not.toBeNull();
        expect(bar!.getAttribute("max")).toBe("1");
        expect(bar!.getAttribute("value")).toBe("0.5");
      }).pipe(
        Effect.scoped,
        Effect.provide(
          Layer.mergeAll(
            running,
            Router.memory({ routes: FullstackRoute, url }),
            TestHost.layer(),
            TestClock.layer(),
          ),
        ),
      ),
    );
  });
});

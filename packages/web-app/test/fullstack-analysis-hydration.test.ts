import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import { FullstackApi } from "../src/fullstack/api";
import { fakeFullstackApi, sampleWorkspacePath } from "../src/fullstack/testing/fake-api";
import { AnalysisUnavailable, type AnalysisProgress } from "../src/fullstack/types";
import { type Context, Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it } from "vite-plus/test";

const url = `/analysis?workspace=${encodeURIComponent(sampleWorkspacePath)}`;
const priorPlot = {
  path: `${sampleWorkspacePath}/results/sample_A/traces.png`,
  kind: "plot",
  fileName: "traces.png",
};

const analysisLayer = (overrides: Partial<Context.Service.Shape<typeof FullstackApi>>) =>
  Layer.mergeAll(
    Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            analysisLatest: (workspacePath) =>
              Effect.succeed({
                ...run("completed"),
                requestId: workspacePath,
                resultFiles: [priorPlot],
              }),
            analysisManifest: (workspacePath) =>
              Effect.succeed({ version: 1, workspacePath, files: [priorPlot] }),
            ...overrides,
          }),
        ),
      ),
    ).pipe(Layer.provide(fakeFullstackApi().layer)),
    Router.memory({ routes: FullstackRoute, url }),
    TestHost.layer(),
    TestClock.layer(),
  );

const run = (status: string): AnalysisProgress => ({
  requestId: "rerun",
  status,
  stage: "traces",
  progress: 50,
  resultFiles: [],
});

const unavailable = (reason: string) =>
  new AnalysisUnavailable({ workspacePath: sampleWorkspacePath, reason });

const selectFirstCrop = (document: Document) => {
  const pos = document.querySelector<HTMLInputElement>('input[aria-label="Position"]')!;
  pos.value = "1";
  pos.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
};

describe("fullstack Analysis SSR -> hydration", () => {
  it.each(["queued", "running", "error", "cancelled", "completed"])(
    "never falls back to the old gallery or PDF when a %s rerun has no results",
    async (status) => {
      await Effect.runPromise(
        Effect.gen(function* () {
          const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
          expect(page.html).not.toContain('data-testid="analysis-gallery"');
          expect(page.document.querySelector('[data-testid="analysis-gallery"]')).toBeNull();
          const save = Array.from(page.document.querySelectorAll("button")).find(
            (button) => button.textContent?.trim() === "Save PDF",
          );
          expect(save?.disabled).toBe(true);
        }).pipe(
          Effect.scoped,
          Effect.provide(
            analysisLayer({
              analysisLatest: () => Effect.succeed(run(status)),
              analysisResults: () =>
                Effect.succeed({
                  ...run("completed"),
                  requestId: "prior",
                  resultFiles: [priorPlot],
                }),
            }),
          ),
        ),
      );
    },
  );

  it("keeps an empty run empty after dismissal even when an older manifest is cached", async () => {
    let latest: AnalysisProgress | null = run("completed");
    const layer = analysisLayer({
      analysisLatest: () => Effect.succeed(latest),
      analysisResults: () =>
        Effect.succeed({ ...run("completed"), requestId: "old", resultFiles: [priorPlot] }),
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        expect(page.document.querySelector('[data-testid="analysis-gallery"]')).toBeNull();
        latest = null;
        yield* TestClock.adjust("1500 millis");
        yield* TestHost.settle;
        expect(page.document.querySelector('[data-testid="analysis-gallery"]')).toBeNull();
        const save = Array.from(page.document.querySelectorAll("button")).find(
          (button) => button.textContent?.trim() === "Save PDF",
        );
        expect(save?.disabled).toBe(true);
      }).pipe(Effect.scoped, Effect.provide(layer)),
    );
  });

  it.each([
    { sample_A: [2], B: [1] },
    { sample_A: [1], B: [1] },
  ])(
    "blocks exclusions for an existing crop that does not uniquely belong to the selected sample",
    async (samplePositions) => {
      let saves = 0;
      const layer = analysisLayer({
        analysisLatest: () =>
          Effect.succeed({ ...run("completed"), resultFiles: [priorPlot], samplePositions }),
        saveExcludedRois: (_, doc) => {
          saves += 1;
          return Effect.succeed(doc);
        },
      });
      await Effect.runPromise(
        Effect.gen(function* () {
          const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
          page.document.querySelector<HTMLButtonElement>('[data-testid="inspect-sample"]')!.click();
          yield* TestHost.settle;
          selectFirstCrop(page.document);
          yield* TestHost.settle;
          const toggle = page.document.querySelector<HTMLButtonElement>(
            '[data-testid="toggle-roi-exclusion"]',
          )!;
          expect(page.document.body.textContent).toContain("ROI crop:");
          expect(toggle.disabled).toBe(true);
          expect(page.document.body.textContent).toContain("does not belong exclusively to");
          expect(page.document.querySelector('[data-testid="open-annotate"]')).toBeNull();
          toggle.click();
          yield* TestHost.settle;
          expect(saves).toBe(0);
        }).pipe(Effect.scoped, Effect.provide(layer)),
      );
    },
  );

  it("only links to an existing crop owned by the selected sample", async () => {
    const layer = analysisLayer({
      analysisLatest: () =>
        Effect.succeed({
          ...run("completed"),
          resultFiles: [priorPlot],
          samplePositions: { sample_A: [1] },
        }),
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        page.document.querySelector<HTMLButtonElement>('[data-testid="inspect-sample"]')!.click();
        yield* TestHost.settle;
        expect(page.document.querySelector('label[for="inspector-position"]')?.textContent).toBe(
          "Position",
        );
        expect(page.document.querySelector('label[for="inspector-roi"]')?.textContent).toBe("ROI");
        expect(page.document.body.textContent).toContain("Excluding an ROI is optional");
        const link = () => page.document.querySelector('[data-testid="open-annotate"]');
        expect(link()).toBeNull();
        selectFirstCrop(page.document);
        yield* TestHost.settle;
        expect(link()?.getAttribute("href")).toBe(
          "/annotate?workspace=" + encodeURIComponent(sampleWorkspacePath) + "&pos=1&roi=0",
        );
        const roi = page.document.querySelector<HTMLInputElement>('input[aria-label="ROI"]')!;
        for (const invalid of ["", "oops", "-1", "0.5", "99"]) {
          roi.value = invalid;
          roi.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
          yield* TestHost.settle;
          expect(link()).toBeNull();
          expect(
            page.document.querySelector<HTMLButtonElement>('[data-testid="toggle-roi-exclusion"]')
              ?.disabled,
          ).toBe(true);
        }
      }).pipe(Effect.scoped, Effect.provide(layer)),
    );
  });

  it("sends the displayed exclusions as the save precondition and shows a stale-tab warning", async () => {
    const current = {
      version: 1,
      excluded: [{ sample: "sample_A", pos: 1, roi: 1, reason: "debris" }],
    } as const;
    let sent: unknown;
    const layer = analysisLayer({
      analysisLatest: () =>
        Effect.succeed({
          ...run("completed"),
          resultFiles: [priorPlot],
          samplePositions: { sample_A: [1] },
        }),
      readExcludedRois: () => Effect.succeed(current),
      saveExcludedRois: (_, _doc, expected) => {
        sent = expected;
        return Effect.fail(unavailable("Exclusions changed. Reload and try again."));
      },
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        page.document.querySelector<HTMLButtonElement>('[data-testid="inspect-sample"]')!.click();
        yield* TestHost.settle;
        selectFirstCrop(page.document);
        yield* TestHost.settle;
        const toggle = page.document.querySelector<HTMLButtonElement>(
          '[data-testid="toggle-roi-exclusion"]',
        )!;
        expect(toggle.disabled).toBe(false);
        toggle.click();
        yield* TestHost.settle;
        expect(sent).toEqual(current);
        expect(page.document.body.textContent).toContain("Exclusions changed.");
        expect(toggle.textContent).toContain("Exclude ROI");
      }).pipe(Effect.scoped, Effect.provide(layer)),
    );
  });

  it("recovers after a failed poll and displays only the new run's plots", async () => {
    let response: "running" | "unavailable" | "completed" = "running";
    const newPlot = { ...priorPlot, path: `${sampleWorkspacePath}/results/B/traces.png` };
    const layer = analysisLayer({
      analysisLatest: () =>
        response === "unavailable"
          ? Effect.fail(unavailable("Connection interrupted."))
          : Effect.succeed({
              ...run(response),
              resultFiles: response === "completed" ? [newPlot] : [],
            }),
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        response = "unavailable";
        yield* TestClock.adjust("1500 millis");
        yield* TestHost.settle;
        expect(page.document.body.textContent).toContain("Connection interrupted.");
        expect(page.document.querySelector('[data-testid="analysis-gallery"]')).toBeNull();
        response = "completed";
        yield* TestClock.adjust("1500 millis");
        yield* TestHost.settle;
        expect(page.document.body.textContent).not.toContain("Connection interrupted.");
        expect(
          page.document.querySelector('[data-testid="analysis-gallery"] img')?.getAttribute("src"),
        ).toContain(encodeURIComponent(newPlot.path));
      }).pipe(Effect.scoped, Effect.provide(layer)),
    );
  });

  it("retains a confirmed empty list when the last previously excluded ROI is included", async () => {
    const previous = { sample: "sample_A", pos: 1, roi: 0 };
    const fake = fakeFullstackApi();
    const api = await Effect.runPromise(FullstackApi.pipe(Effect.provide(fake.layer)));
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        page.document.querySelector<HTMLButtonElement>('[data-testid="inspect-sample"]')!.click();
        yield* TestHost.settle;
        selectFirstCrop(page.document);
        yield* TestHost.settle;
        const toggle = () =>
          page.document.querySelector<HTMLButtonElement>('[data-testid="toggle-roi-exclusion"]')!;
        expect(toggle().textContent).toContain("Include ROI again");
        toggle().click();
        yield* TestHost.settle;
        expect(fake.excludedRoisSaves).toEqual([{ version: 1, excluded: [] }]);
        expect(toggle().textContent).toContain("Exclude ROI");
        toggle().click();
        yield* TestHost.settle;
        expect(fake.excludedRois().excluded).toEqual([previous]);
      }).pipe(
        Effect.scoped,
        Effect.provide(
          analysisLayer({
            readExcludedRois: () => Effect.succeed({ version: 1, excluded: [previous] }),
            saveExcludedRois: api.saveExcludedRois,
          }),
        ),
      ),
    );
  });

  it("keeps the previous exclusion list until a save succeeds and allows a retry", async () => {
    let requests = 0;
    const layer = analysisLayer({
      saveExcludedRois: (_, doc) => {
        requests += 1;
        return requests === 1
          ? Effect.sleep("1 second").pipe(Effect.andThen(Effect.fail(unavailable("Disk full."))))
          : Effect.succeed(doc);
      },
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        page.document.querySelector<HTMLButtonElement>('[data-testid="inspect-sample"]')!.click();
        yield* TestHost.settle;
        selectFirstCrop(page.document);
        yield* TestHost.settle;
        const toggle = () =>
          page.document.querySelector<HTMLButtonElement>('[data-testid="toggle-roi-exclusion"]')!;
        toggle().click();
        yield* TestHost.settle;
        expect(toggle().disabled).toBe(true);
        toggle().click();
        yield* TestClock.adjust("1 second");
        yield* TestHost.settle;
        expect(requests).toBe(1);
        expect(page.document.body.textContent).toContain("Disk full.");
        expect(toggle().disabled).toBe(false);
        expect(toggle().textContent).toContain("Exclude ROI");
        toggle().click();
        yield* TestHost.settle;
        expect(requests).toBe(2);
        expect(toggle().textContent).toContain("Include ROI again");
      }).pipe(Effect.scoped, Effect.provide(layer)),
    );
  });

  it("can remove a stale exclusion after a failed run without exposing old plots", async () => {
    const fake = fakeFullstackApi();
    const api = await Effect.runPromise(FullstackApi.pipe(Effect.provide(fake.layer)));
    const layer = analysisLayer({
      analysisLatest: () => Effect.succeed(run("error")),
      readExcludedRois: () =>
        Effect.succeed({ version: 1, excluded: [{ sample: "retired", pos: 9, roi: 2 }] }),
      saveExcludedRois: api.saveExcludedRois,
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        expect(page.document.querySelector('[data-testid="analysis-gallery"]')).toBeNull();
        const include = Array.from(page.document.querySelectorAll("button")).find(
          (button) => button.textContent?.trim() === "Include",
        );
        include!.click();
        yield* TestHost.settle;
        expect(fake.excludedRoisSaves).toEqual([{ version: 1, excluded: [] }]);
        expect(page.document.body.textContent).not.toContain("retired");
      }).pipe(Effect.scoped, Effect.provide(layer)),
    );
  });

  it("never overwrites exclusions when reading the existing file failed", async () => {
    const layer = analysisLayer({
      readExcludedRois: () => Effect.fail(unavailable("Unreadable exclusions.")),
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        page.document.querySelector<HTMLButtonElement>('[data-testid="inspect-sample"]')!.click();
        yield* TestHost.settle;
        expect(page.document.body.textContent).not.toContain("No ROIs excluded.");
        expect(page.document.body.textContent).toContain("Unreadable exclusions.");
        expect(
          page.document.querySelector<HTMLButtonElement>('[data-testid="toggle-roi-exclusion"]')
            ?.disabled,
        ).toBe(true);
      }).pipe(Effect.scoped, Effect.provide(layer)),
    );
  });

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
            analysisLatest: (workspacePath) =>
              api.analysisManifest(workspacePath).pipe(
                Effect.map((manifest) => ({
                  ...run("completed"),
                  requestId: workspacePath,
                  resultFiles: [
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
        const plotUrl = `/api/files?workspace=${encodeURIComponent(sampleWorkspacePath)}&path=${encodeURIComponent(plotPath)}&run=${encodeURIComponent(sampleWorkspacePath)}`;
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
            analysisLatest: (workspacePath) =>
              api.analysisManifest(workspacePath).pipe(
                Effect.map((manifest) => ({
                  ...run("completed"),
                  requestId: workspacePath,
                  resultFiles: [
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
        expect(toggle?.disabled).toBe(true);
        toggle?.click();
        yield* TestHost.settle;
        expect(fake.excludedRoisSaves).toHaveLength(0);
        selectFirstCrop(page.document);
        yield* TestHost.settle;
        expect(toggle?.disabled).toBe(false);
        expect(page.document.querySelector('[data-testid="open-annotate"]')).toBeNull();
        expect(page.document.body.textContent).toContain("choose the Position and ROI manually");
        toggle?.click();
        yield* TestHost.settle;
        expect(fake.excludedRoisSaves).toHaveLength(1);
        expect(fake.excludedRois().excluded).toEqual([{ sample: "sample A", pos: 1, roi: 0 }]);
        expect(
          page.document.querySelector('[data-testid="traces-inspector"]')?.textContent,
        ).toContain("sample A · Pos1 · ROI 0");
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

import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApi } from "../src/fullstack/api";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import {
  fakeFullstackApi,
  sampleFrame,
  sampleWorkspacePath,
} from "../src/fullstack/testing/fake-api";
import type { RoiFrameIndex } from "../src/fullstack/types";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it } from "vite-plus/test";

const url = `/annotate?workspace=${encodeURIComponent(sampleWorkspacePath)}`;

const roiPosition = (pos: number, count: number, times: number[]) => ({
  pos,
  times,
  channels: [0],
  zSlices: [0],
  rois: Array.from({ length: count }, (_, roi) => ({
    roi,
    fileName: `roi${roi}.tif`,
    x: 0,
    y: 0,
    w: 2,
    h: 2,
  })),
});

describe("fullstack Annotate SSR -> hydration", () => {
  it("adopts the ROI editor and saves a label selection", async () => {
    const fake = fakeFullstackApi();
    await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        expect(server.adopted.some((path) => path.includes("AnnotatePage"))).toBe(true);
        expect(server.html).toContain("Save annotation");
        expect(server.html).toContain("Label");

        const rightRail = server.document.querySelector<HTMLElement>(
          'aside[aria-label="Right panel"]',
        );
        expect(rightRail).not.toBeNull();
        const mode = Array.from(rightRail!.querySelectorAll<HTMLButtonElement>("button")).find(
          (button) => button.textContent?.trim() === "Classification",
        );
        mode!.click();
        yield* TestHost.settle;
        const label = rightRail!.querySelector<HTMLButtonElement>('button[title="Live"]');
        expect(label).not.toBeNull();
        label!.click();
        yield* TestHost.settle;

        const button = (text: string) =>
          Array.from(server.document.querySelectorAll<HTMLButtonElement>("button")).find(
            (element) => element.textContent?.trim() === text,
          )!;
        button("Analyze").click();
        yield* TestHost.settle;
        expect(
          server.document.querySelector('[aria-label="Unsaved annotation changes"]'),
        ).not.toBeNull();
        button("Cancel").click();
        yield* TestHost.settle;
        expect(fake.analysisRuns).toHaveLength(0);
        expect(fake.annotationSaves).toHaveLength(0);

        const save = rightRail!.querySelector<HTMLButtonElement>(
          'button[aria-label="Save annotation"]',
        );
        expect(save).not.toBeUndefined();
        expect(save!.disabled).toBe(false);
        save!.click();
        yield* TestHost.settle;
      }).pipe(
        Effect.scoped,
        Effect.provide(
          Layer.mergeAll(
            fake.layer,
            Router.memory({ routes: FullstackRoute, url }),
            TestHost.layer(),
            TestClock.layer(),
          ),
        ),
      ),
    );
    expect(fake.annotationSaves).toHaveLength(1);
    expect(fake.annotationSaves[0]?.annotation).toMatchObject({
      classificationLabelId: "label-live",
    });
  });

  it("compares matching ROIs and opens a cell at the shared frame", async () => {
    const fake = fakeFullstackApi();
    const requests: RoiFrameIndex[] = [];
    const apiLayer = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            scanRoiWorkspace: () =>
              Effect.succeed({
                version: 1,
                positions: [
                  roiPosition(1, 17, [0, 6]),
                  roiPosition(2, 9, [0, 6]),
                  roiPosition(3, 1, [12]),
                ],
              }),
            loadRoiFrame: (_workspace, index) => {
              requests.push(index);
              return Effect.succeed({
                ...sampleFrame,
                contrastMin: index.pos * 10,
                contrastMax: index.pos * 100,
              });
            },
            loadRoiAnnotation: (_workspace, { pos, roi }) =>
              Effect.succeed({
                annotation: { classificationLabelId: pos === 2 && roi === 8 ? "label-live" : null },
              }),
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));

    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        const button = (text: string) =>
          Array.from(page.document.querySelectorAll<HTMLButtonElement>("button")).find(
            (element) => element.textContent?.trim() === text,
          )!;
        const grid = () => page.document.querySelector('[aria-label="ROI comparison"]');
        const tileCount = () => grid()?.querySelectorAll("button").length;
        const openLabeledTile = () =>
          grid()?.querySelector<HTMLButtonElement>(
            'button[aria-label="Open Position 2, ROI 8 · Live"]',
          );
        const contrast = () => page.document.querySelector('[aria-label="Contrast"]');
        const frameInput = () =>
          page.document.querySelector<HTMLInputElement>('input[type="range"][aria-label="Frame"]');

        button("Classification").click();
        yield* TestHost.settle;
        button("Compare cells").click();
        yield* TestHost.settle;
        expect(tileCount()).toBe(25);
        expect(grid()?.querySelectorAll("canvas")).toHaveLength(25);
        expect(page.document.body.textContent).toContain("1–25 of 26");
        expect(
          contrast()
            ?.querySelector('[aria-label="Minimum contrast"]')
            ?.getAttribute("aria-valuenow"),
        ).toBe("10");
        expect(
          contrast()
            ?.querySelector('[aria-label="Maximum contrast"]')
            ?.getAttribute("aria-valuenow"),
        ).toBe("200");

        page.document.querySelector<HTMLButtonElement>('[aria-label="Next grid page"]')!.click();
        yield* TestHost.settle;
        expect(tileCount()).toBe(1);
        expect(openLabeledTile()).toBeTruthy();

        button("4×4").click();
        yield* TestHost.settle;
        expect(tileCount()).toBe(16);

        requests.length = 0;
        frameInput()!.dispatchEvent(
          new page.document.defaultView!.KeyboardEvent("keydown", { key: "End", bubbles: true }),
        );
        yield* TestHost.settle;
        expect(requests.length).toBeGreaterThanOrEqual(16);
        expect(
          requests.every(({ time, channel, z }) => time === 6 && channel === 0 && z === 0),
        ).toBe(true);

        page.document.querySelector<HTMLButtonElement>('[aria-label="Next grid page"]')!.click();
        yield* TestHost.settle;
        expect(tileCount()).toBe(10);

        button("Compare cells").click();
        yield* TestHost.settle;
        page.document.querySelector<HTMLButtonElement>('button[title="Live"]')!.click();
        yield* TestHost.settle;
        button("Compare cells").click();
        yield* TestHost.settle;
        requests.length = 0;
        openLabeledTile()!.click();
        yield* TestHost.settle;
        expect(
          page.document.querySelector('[aria-label="Unsaved annotation changes"]'),
        ).not.toBeNull();
        expect(requests).toHaveLength(0);
        button("Skip Save").click();
        yield* TestHost.settle;

        expect(grid()).toBeNull();
        expect(requests.at(-1)).toEqual({ pos: 2, roi: 8, time: 6, channel: 0, z: 0 });
        expect(page.document.querySelector('[data-testid="annotate-status"]')?.textContent).toBe(
          "Annotation loaded.",
        );
        expect(button("Classification").getAttribute("aria-pressed")).toBe("true");
        expect(
          page.document.querySelector('button[title="Live"]')?.getAttribute("aria-pressed"),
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
});

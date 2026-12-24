import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { Story, TestHost } from "@effect/ui/testing";
import { SaveRoiAnnotation } from "../src/fullstack/annotate-commands";
import { AnnotateMessage } from "../src/fullstack/annotate-messages";
import { FullstackApi } from "../src/fullstack/api";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import * as maskPng from "../src/fullstack/mask-png";
import { AnnotateWorkspaceNoDeps } from "../src/fullstack/pages/annotate-page";
import {
  fakeFullstackApi,
  sampleFrame,
  sampleWorkspacePath,
} from "../src/fullstack/testing/fake-api";
import type { RoiFrameIndex } from "../src/fullstack/types";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it, vi } from "vite-plus/test";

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
  it.each(["pos=9&roi=0", "pos=1&roi=7", "pos=1&roi=bad", "pos=-1&roi=0", "roi=0"])(
    "does not substitute the first crop for an invalid link (%s)",
    async (search) => {
      const fake = fakeFullstackApi();
      await Effect.runPromise(
        Effect.gen(function* () {
          const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
          expect(page.document.body.textContent).toContain("Requested crop unavailable");
          expect(page.adopted.some((path) => path.includes("AnnotateWorkspace"))).toBe(false);
          expect(page.document.querySelector('[aria-label="Save annotation"]')).toBeNull();
        }).pipe(
          Effect.scoped,
          Effect.provide(
            Layer.mergeAll(
              fake.layer,
              Router.memory({ routes: FullstackRoute, url: url + "&" + search }),
              TestHost.layer(),
              TestClock.layer(),
            ),
          ),
        ),
      );
    },
  );

  it("loads the requested crop even when it is not the first one", async () => {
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
                positions: [roiPosition(1, 1, [0]), roiPosition(2, 2, [0])],
              }),
            loadRoiFrame: (_, frame) => {
              requests.push(frame);
              return Effect.succeed(sampleFrame);
            },
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        expect(page.adopted.some((path) => path.includes("AnnotateWorkspace"))).toBe(true);
        expect(requests[0]).toMatchObject({ pos: 2, roi: 1 });
      }).pipe(
        Effect.scoped,
        Effect.provide(
          Layer.mergeAll(
            apiLayer,
            Router.memory({ routes: FullstackRoute, url: url + "&pos=2&roi=1" }),
            TestHost.layer(),
            TestClock.layer(),
          ),
        ),
      ),
    );
  });

  it("keeps edits made during a save and waits before opening the next ROI", async () => {
    await Effect.runPromise(
      Effect.gen(function* () {
        const editor = yield* Story.make(AnnotateWorkspaceNoDeps, {
          workspacePath: sampleWorkspacePath,
          scan: { version: 1, positions: [roiPosition(1, 2, [0])] },
          labels: [{ id: "label-live", name: "Live", color: "#22c55e" }],
        });
        const submitted = {
          classificationLabelId: "label-live",
          mask: new Uint8Array([0, 0, 1, 0]),
        };
        const edit = new Uint8Array([0, 1, 1, 0]);
        editor
          .send(AnnotateMessage.FrameLoaded({ frame: sampleFrame }))
          .send(AnnotateMessage.AnnotationLoaded({ annotation: {}, mask: new Uint8Array(4) }))
          .send(AnnotateMessage.AnnotationCommitted(submitted))
          .send(AnnotateMessage.SelectionChanged({ pos: 1, roi: 1, channel: 0, time: 0, z: 0 }))
          .send(AnnotateMessage.SaveRequested())
          .expectExact(SaveRoiAnnotation);
        expect(editor.pending[0]?.command.args).toMatchObject({
          frame: { pos: 1, roi: 0 },
          mask: { bytes: submitted.mask },
        });
        editor
          .send(AnnotateMessage.MaskCommitted({ mask: edit }))
          .resolve(SaveRoiAnnotation, AnnotateMessage.AnnotationSaved());
        expect(editor.model.roi).toBe(0);
        expect(editor.model.saved).toEqual(submitted);
        expect(editor.model.mask).toEqual(edit);
        expect(editor.model.annotationDirty).toBe(true);
        expect(editor.model.pending?.kind).toBe("frame");
        editor
          .send(AnnotateMessage.SaveRequested())
          .resolve(SaveRoiAnnotation, AnnotateMessage.AnnotationFailed({ reason: "Write failed" }));
        expect(editor.model.annotationDirty).toBe(true);
        expect(editor.model.notice).toContain("Write failed");
        editor.send(AnnotateMessage.NavigationCancelled()).send(AnnotateMessage.Discard());
        expect(editor.model.mask).toEqual(submitted.mask);
        expect(editor.model.annotationDirty).toBe(false);
      }).pipe(Effect.scoped),
    );
  });

  it.each(["wrong dimensions", "truncated raw mask", "unreadable PNG"])(
    "reports %s and prevents editing a corrupted annotation",
    async (issue) => {
      const fake = fakeFullstackApi();
      const apiLayer = Layer.effect(
        FullstackApi,
        FullstackApi.pipe(
          Effect.map((api) =>
            FullstackApi.of({
              ...api,
              loadRoiAnnotation: () =>
                Effect.succeed({
                  annotation: { classificationLabelId: "label-live" },
                  mask: {
                    width: issue === "wrong dimensions" ? 4 : 2,
                    height: issue === "wrong dimensions" ? 1 : 2,
                    format: issue === "unreadable PNG" ? "png" : "raw",
                    bytes: new Uint8Array(issue === "truncated raw mask" ? 3 : 4),
                  },
                }),
            }),
          ),
        ),
      ).pipe(Layer.provide(fake.layer));
      const decode = vi.spyOn(maskPng, "decodeMaskPng").mockRejectedValue(new Error("Broken PNG"));
      try {
        await Effect.runPromise(
          Effect.gen(function* () {
            const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
              budget: "2 seconds",
            });
            expect(page.document.body.textContent).toContain("Could not load ROIs");
            expect(page.document.body.textContent).toMatch(/annotation mask/i);
            expect(
              page.document.querySelector<HTMLButtonElement>('[aria-label="Save annotation"]')
                ?.disabled,
            ).toBe(true);
            expect(decode).toHaveBeenCalledTimes(issue === "unreadable PNG" ? 1 : 0);
            expect(fake.annotationSaves).toHaveLength(0);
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
      } finally {
        decode.mockRestore();
      }
    },
  );

  it("adopts the ROI editor and saves a label selection", async () => {
    const fake = fakeFullstackApi();
    await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        expect(server.adopted.some((path) => path.includes("AnnotatePage"))).toBe(true);
        expect(server.adopted.some((path) => path.includes("AnnotateWorkspace"))).toBe(true);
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

  it("drops the discarded undo history when returning to the editor", async () => {
    const fake = fakeFullstackApi();
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        const button = (text: string) =>
          Array.from(page.document.querySelectorAll<HTMLButtonElement>("button")).find(
            (element) => element.textContent?.trim() === text,
          )!;
        const label = () => page.document.querySelector<HTMLButtonElement>('button[title="Live"]')!;
        label().click();
        yield* TestHost.settle;
        expect(button("Undo").disabled).toBe(false);
        page.document.querySelector<HTMLAnchorElement>('a[data-section="align"]')!.click();
        yield* TestHost.settle;
        button("Skip Save").click();
        yield* TestHost.settle;
        expect(page.document.body.textContent).toContain("Auto-detect");
        const router = yield* Router.Router;
        yield* router.back;
        yield* TestHost.settle;
        expect(page.document.body.textContent).toContain("Annotation loaded.");
        expect(label().getAttribute("aria-pressed")).toBe("false");
        expect(button("Undo").disabled).toBe(true);
        expect(fake.annotationSaves).toHaveLength(0);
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

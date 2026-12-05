import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import { FullstackApi } from "../src/fullstack/api";
import {
  fakeFullstackApi,
  sampleAssayDocument,
  sampleWorkspacePath,
} from "../src/fullstack/testing/fake-api";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it } from "vite-plus/test";

const url = `/align?workspace=${encodeURIComponent(sampleWorkspacePath)}`;

const buttonByText = (root: ParentNode, text: string): HTMLButtonElement => {
  const button = Array.from(root.querySelectorAll("button")).find(
    (candidate) => candidate.textContent?.trim() === text,
  );
  if (button === undefined) throw new Error(`button ${text} not found`);
  return button;
};

describe("fullstack Align SSR -> hydration", () => {
  it("uses one frame navigator and resolves slider indices to sparse time tags", async () => {
    const fake = fakeFullstackApi({
      assayJson: JSON.stringify({
        ...sampleAssayDocument,
        positionIndexVersion: undefined,
        samples: [{ name: "A", positions: "67" }],
      }),
    });
    const times = [0, 6, 12, 18, 24, 30, 36, 42];
    const requestedTimes: number[] = [];
    const apiLayer = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            inspectSource: (source) =>
              api.inspectSource(source).pipe(
                Effect.map((scan) => ({
                  ...scan,
                  positions: [67, 78],
                  labels: ["67", "78"],
                  times,
                })),
              ),
            listSavedBboxPositions: () => Effect.succeed([67]),
            readWorkspace: (workspacePath) =>
              api
                .readWorkspace(workspacePath)
                .pipe(Effect.map((workspace) => ({ ...workspace, roiPositions: [67] }))),
            loadFrame: (source, frame) => {
              requestedTimes.push(frame.time);
              return api.loadFrame(source, frame);
            },
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));

    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "3 seconds",
        });
        const slider = () =>
          page.document.querySelector<HTMLInputElement>('input[type="range"][aria-label="Frame"]');
        expect(page.document.body.textContent).toContain("Position 67 (1/1)");
        expect(buttonByText(page.document, "Next").disabled).toBe(true);
        expect(slider()?.getAttribute("aria-valuetext")).toBe("42, frame 8 of 8");
        const window = page.document.defaultView!;
        slider()?.dispatchEvent(
          new window.KeyboardEvent("keydown", { key: "Home", bubbles: true }),
        );
        yield* TestHost.settle;
        expect(requestedTimes.at(-1)).toBe(0);

        const nextButtons = page.document.querySelectorAll<HTMLButtonElement>(
          'button[aria-label="Next Frame"]',
        );
        expect(nextButtons).toHaveLength(1);
        nextButtons[0]?.click();
        yield* TestHost.settle;

        expect(slider()?.getAttribute("aria-valuenow")).toBe("1");
        expect(slider()?.getAttribute("aria-valuetext")).toBe("6, frame 2 of 8");
        expect(requestedTimes).toContain(6);

        slider()?.dispatchEvent(
          new window.KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }),
        );
        yield* TestHost.settle;

        expect(requestedTimes.at(-1)).toBe(12);
        expect(slider()?.getAttribute("aria-valuetext")).toBe("12, frame 3 of 8");

        buttonByText(page.document, "Crop").click();
        yield* TestHost.settle;
        const collision = page.document.querySelector(
          '[aria-labelledby="align-crop-confirm-title"]',
        );
        expect(collision?.textContent).toContain("Existing output: Pos67.");
        expect(collision?.textContent).not.toContain("Pos78");
        buttonByText(page.document, "Skip Existing").click();
        yield* TestHost.settle;
        expect(fake.cropRequests).toHaveLength(0);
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

  it("guards edits and crops the selected saved positions as a batch", async () => {
    const width = 64;
    const height = 64;
    const pixels = new Uint16Array(width * height);
    for (let index = 0; index < pixels.length; index += 1) pixels[index] = index % 257;
    const fake = fakeFullstackApi({
      frame: { width, height, contrastMin: 0, contrastMax: 256, pixels },
      assayJson: JSON.stringify({
        ...sampleAssayDocument,
        samples: [{ name: "Batch", positions: "0:1" }],
      }),
    });
    const starts: { readonly positions: readonly number[]; readonly overwrite: boolean }[] = [];
    let cropInspections = 0;
    const apiLayer = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            inspectCropPosition: (input) => {
              cropInspections += 1;
              return api.inspectCropPosition(input);
            },
            readWorkspace: (workspacePath) =>
              api.readWorkspace(workspacePath).pipe(
                Effect.map((workspace) => ({
                  ...workspace,
                  roiPositions: fake.cropRequests.length > 0 ? [1] : [],
                })),
              ),
            startCrop: (input) => {
              starts.push({ positions: input.positions, overwrite: input.overwrite });
              return api.startCrop(input);
            },
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));
    await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "3 seconds",
        });

        expect(server.adopted.some((path) => path.includes("AlignPage"))).toBe(true);
        expect(server.adopted.some((path) => path.includes("AlignStage"))).toBe(true);
        expect(server.html).toContain("Position");
        expect(server.html).toContain("Auto-detect");

        const detect = buttonByText(server.document, "Auto-detect");
        detect.click();
        yield* TestHost.settle;
        const unsaved = () => {
          const dialog = server.document.querySelector('[aria-labelledby="align-unsaved-title"]');
          if (dialog === null) throw new Error("Missing unsaved alignment dialog");
          return dialog;
        };
        expect(server.document.body.textContent).toContain("Unsaved changes");

        buttonByText(server.document, "Next").click();
        yield* TestHost.settle;
        expect(unsaved().textContent).toContain("Save Pos1 before leaving it?");
        buttonByText(unsaved(), "Cancel").click();
        yield* TestHost.settle;
        expect(server.document.body.textContent).toContain("Position 1");

        server.document.querySelector<HTMLAnchorElement>('a[data-section="analysis"]')?.click();
        yield* TestHost.settle;
        expect(unsaved().textContent).toContain("Save Pos1 before leaving it?");
        buttonByText(unsaved(), "Cancel").click();
        yield* TestHost.settle;

        buttonByText(server.document, "Crop").click();
        yield* TestHost.settle;
        expect(unsaved().textContent).toContain("Save Pos1 before cropping?");
        expect(cropInspections).toBe(0);
        const save = buttonByText(unsaved(), "Save");
        expect(save.disabled).toBe(false);
        save.click();
        yield* TestHost.settle;

        expect(cropInspections).toBe(0);
        const incomplete = server.document.querySelector(
          '[aria-labelledby="align-crop-unaligned-title"]',
        );
        expect(incomplete?.textContent).toContain("Save an alignment for Pos2");
        buttonByText(server.document, "Go to unaligned").click();
        yield* TestHost.settle;
        expect(server.document.body.textContent).toContain("Position 2");
        buttonByText(server.document, "Auto-detect").click();
        yield* TestHost.settle;
        buttonByText(server.document, "Save").click();
        yield* TestHost.settle;
        buttonByText(server.document, "Back").click();
        yield* TestHost.settle;
        expect(server.document.body.textContent).not.toContain("Start crop");
        expect(fake.cropRequests).toHaveLength(0);

        buttonByText(server.document, "Crop").click();
        yield* TestHost.settle;
        buttonByText(server.document, "Start crop").click();
        yield* TestHost.settle;
        yield* TestClock.adjust("400 millis");
        yield* TestHost.settle;
        expect(
          server.document.querySelector('[data-testid="align-crop-progress"]')?.textContent,
        ).toContain("completed: 2/2 positions");
        expect(starts).toEqual([{ positions: [1, 2], overwrite: false }]);
        expect(buttonByText(server.document, "Crop").disabled).toBe(false);

        buttonByText(server.document, "Crop").click();
        yield* TestHost.settle;
        const collision = server.document.querySelector(
          '[role="dialog"][aria-labelledby="align-crop-confirm-title"]',
        );
        expect(collision?.textContent).toContain("Crop targets: Pos1, Pos2.");
        expect(collision?.textContent).toContain("Existing output: Pos1.");
        buttonByText(server.document, "Skip Existing").click();
        yield* TestHost.settle;
        expect(starts.at(-1)).toEqual({ positions: [2], overwrite: false });
        yield* TestClock.adjust("400 millis");
        yield* TestHost.settle;

        buttonByText(server.document, "Crop").click();
        yield* TestHost.settle;
        buttonByText(server.document, "Overwrite").click();
        yield* TestHost.settle;
        expect(starts.at(-1)).toEqual({ positions: [1, 2], overwrite: true });
        yield* TestClock.adjust("400 millis");
        yield* TestHost.settle;

        server.document
          .querySelector<HTMLButtonElement>('button[aria-label="Show grid overlay"]')
          ?.click();
        yield* TestHost.settle;
        buttonByText(server.document, "Next").click();
        yield* TestHost.settle;
        buttonByText(unsaved(), "Skip Save").click();
        yield* TestHost.settle;
        expect(server.document.body.textContent).toContain("Position 2");
        buttonByText(server.document, "Back").click();
        yield* TestHost.settle;
        expect(server.document.body.textContent).toContain("Position 1 (1/2) · Saved");

        server.document
          .querySelector<HTMLButtonElement>('button[aria-label="Show grid overlay"]')
          ?.click();
        yield* TestHost.settle;
        server.document.querySelector<HTMLAnchorElement>('a[data-section="analysis"]')?.click();
        yield* TestHost.settle;
        buttonByText(unsaved(), "Skip Save").click();
        yield* TestHost.settle;
        expect(server.document.querySelector('[data-testid="analysis-page"]')).not.toBeNull();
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

    expect(fake.bboxSaves).toHaveLength(2);
    expect(fake.bboxSaves[0]?.pos).toBe(1);
    expect(fake.savedBbox).toEqual([1, 2]);
    expect(fake.cropRequests).toHaveLength(3);
    expect(cropInspections).toBe(0);
  });

  it("keeps the preview but disables crop when a configured sample cannot resolve", async () => {
    const fake = fakeFullstackApi({
      assayJson: JSON.stringify({
        ...sampleAssayDocument,
        samples: [
          { name: "In scope", positions: "0" },
          { name: "Missing", positions: "100" },
        ],
      }),
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "3 seconds",
        });
        expect(page.document.body.textContent).toContain(
          'Sample "Missing" does not select valid positions',
        );
        const crop = buttonByText(page.document, "Crop");
        expect(crop.disabled).toBe(true);
        crop.click();
        yield* TestHost.settle;
        expect(fake.cropRequests).toHaveLength(0);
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
});

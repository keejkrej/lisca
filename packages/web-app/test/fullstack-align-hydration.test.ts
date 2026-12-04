import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import { fakeFullstackApi, sampleWorkspacePath } from "../src/fullstack/testing/fake-api";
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
  it("adopts the stage and runs detect + save commands", async () => {
    const width = 64;
    const height = 64;
    const pixels = new Uint16Array(width * height);
    for (let index = 0; index < pixels.length; index += 1) pixels[index] = index % 257;
    const fake = fakeFullstackApi({
      frame: { width, height, contrastMin: 0, contrastMax: 256, pixels },
    });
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

        const save = buttonByText(server.document, "Save");
        expect(save.disabled).toBe(false);
        save.click();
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

    expect(fake.bboxSaves).toHaveLength(1);
    expect(fake.bboxSaves[0]?.pos).toBe(1);
    expect(fake.savedBbox).toEqual([1]);
  });
});

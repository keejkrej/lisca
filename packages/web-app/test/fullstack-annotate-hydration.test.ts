import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import { fakeFullstackApi, sampleWorkspacePath } from "../src/fullstack/testing/fake-api";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it } from "vite-plus/test";

const url = `/annotate?workspace=${encodeURIComponent(sampleWorkspacePath)}`;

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
});

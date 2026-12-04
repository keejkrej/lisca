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

        const label = server.document.querySelector<HTMLSelectElement>(
          'select[aria-label="Label"]',
        );
        expect(label).not.toBeNull();
        expect(label!.value).toBe("label-live");

        label!.value = "label-live";
        label!.dispatchEvent(new Event("change", { bubbles: true }));
        yield* TestHost.settle;

        const save = Array.from(server.document.querySelectorAll("button")).find(
          (button) => button.textContent?.trim() === "Save annotation",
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
  });
});

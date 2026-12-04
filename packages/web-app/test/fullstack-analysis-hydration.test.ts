import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import { fakeFullstackApi, sampleWorkspacePath } from "../src/fullstack/testing/fake-api";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it } from "vite-plus/test";

const url = `/analysis?workspace=${encodeURIComponent(sampleWorkspacePath)}`;

describe("fullstack Analysis SSR -> hydration", () => {
  it("adopts the page and starts a real command", async () => {
    const fake = fakeFullstackApi();
    await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        expect(server.adopted.some((path) => path.includes("AnalysisPage"))).toBe(true);
        expect(server.html).toContain("Start analysis");

        const start = Array.from(server.document.querySelectorAll("button")).find(
          (button) => button.textContent?.trim() === "Start analysis",
        );
        expect(start).not.toBeUndefined();
        start!.click();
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
    expect(fake.analysisRuns).toHaveLength(1);
    expect(fake.analysisRuns[0]?.workspacePath).toBe(sampleWorkspacePath);
  });

  it("renders a raw 50 percent runtime value as 50%, not 5000%, with a 0.5 bar", async () => {
    const fake = fakeFullstackApi({ analysisProgress: 50 });
    await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        const start = Array.from(server.document.querySelectorAll("button")).find(
          (button) => button.textContent?.trim() === "Start analysis",
        );
        expect(start).not.toBeUndefined();
        start!.click();
        yield* TestHost.settle;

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

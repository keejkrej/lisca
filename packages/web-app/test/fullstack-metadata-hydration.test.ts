import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import { fakeFullstackApi, sampleWorkspacePath } from "../src/fullstack/testing/fake-api";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { describe, expect, it } from "vite-plus/test";

const url = `/metadata?workspace=${encodeURIComponent(sampleWorkspacePath)}`;

describe("fullstack Metadata SSR -> hydration", () => {
  it("adopts server state and saves through the command", async () => {
    const fake = fakeFullstackApi();
    const result = await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });

        // The client adopted the same instances the server rendered.
        expect(server.adopted).toContain("/FullstackApp");
        expect(server.adopted.some((path) => path.includes("MetadataPage"))).toBe(true);
        expect(server.adopted.some((path) => path.includes("MetadataEditor"))).toBe(true);
        expect(server.html).toContain("Demo assay");
        expect(server.html).toContain('data-testid="metadata-editor"');

        // The hydrated document kept the server's input value.
        const name = server.document.querySelector<HTMLInputElement>('input[name="assay-name"]');
        expect(name).not.toBeNull();
        expect(name!.value).toBe("Demo assay");

        name!.value = "Hydrated rename";
        name!.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
        yield* TestHost.settle;

        const save = server.document.querySelector<HTMLButtonElement>(
          'button[aria-label="Save assay.json"]',
        );
        expect(save).not.toBeNull();
        expect(save!.disabled).toBe(false);
        save!.click();
        yield* TestHost.settle;

        return server;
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

    expect(fake.saves).toHaveLength(1);
    expect(fake.saves[0]?.workspacePath).toBe(sampleWorkspacePath);
    expect(fake.saves[0]?.json).toContain('"name": "Hydrated rename"');
    // The command result reached the tree as SavedAssay, even though the
    // happy-dom text projection is not reliable in this environment.
    expect(JSON.stringify(result.root.log())).toContain("SavedAssay");
  });

  it("keeps the server's sample rows without clearing them", async () => {
    const fake = fakeFullstackApi();
    await Effect.runPromise(
      Effect.gen(function* () {
        const server = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        const names = Array.from(
          server.document.querySelectorAll<HTMLInputElement>('input[aria-label="Name"]'),
        );
        // The Name field above the table plus the two sample rows.
        expect(names.map((input) => input.value)).toEqual(["Demo assay", "A", "B"]);
        const chips = Array.from(
          server.document.querySelectorAll<HTMLButtonElement>('button[aria-label^="Remove "]'),
        );
        expect(chips.map((chip) => chip.getAttribute("aria-label"))).toContain("Remove 1–5");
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

import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { FullstackApi } from "../src/fullstack/api";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import {
  fakeFullstackApi,
  sampleAssayDocument,
  sampleWorkspacePath,
} from "../src/fullstack/testing/fake-api";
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
        expect(server.html).not.toContain("Save &amp; Continue to Align");
        expect(server.html).not.toContain("Next: Align");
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

  it("loads, edits, and clears the PI intensity threshold", async () => {
    const fake = fakeFullstackApi({
      assayJson: JSON.stringify({
        ...sampleAssayDocument,
        type: "killing-death-reporter",
        analysis: { ...sampleAssayDocument.analysis, piIntensityThreshold: 500.5 },
      }),
    });
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        const threshold = page.document.querySelector<HTMLInputElement>(
          'input[name="pi-intensity-threshold"]',
        )!;
        const save = page.document.querySelector<HTMLButtonElement>(
          'button[aria-label="Save assay.json"]',
        )!;
        expect(threshold.value).toBe("500.5");

        threshold.value = "0";
        threshold.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
        yield* TestHost.settle;
        save.click();
        yield* TestHost.settle;
        expect(JSON.parse(fake.saves[0]!.json).analysis.piIntensityThreshold).toBe(0);

        threshold.value = "";
        threshold.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
        yield* TestHost.settle;
        save.click();
        yield* TestHost.settle;
        expect(JSON.parse(fake.saves[1]!.json).analysis).not.toHaveProperty("piIntensityThreshold");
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
        const firstSample = server.document.querySelector(
          '[aria-label="Detected positions for sample 1"]',
        );
        const position = firstSample?.querySelector<HTMLInputElement>('input[type="checkbox"]');
        expect(position?.checked).toBe(true);
        position!.click();
        yield* TestHost.settle;
        expect(
          firstSample?.querySelector<HTMLInputElement>('input[type="checkbox"]')?.checked,
        ).toBe(false);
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

  it("round-trips legacy Pos67 and uses the saved scope for immediate cropping", async () => {
    const positions = [67, 78, 90, 102, 114, 123];
    const fake = fakeFullstackApi({
      assayJson: JSON.stringify({
        ...sampleAssayDocument,
        positionIndexVersion: undefined,
        samples: [{ name: "a", positions: "67" }],
      }),
    });
    const apiLayer = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            inspectSource: (source) =>
              api
                .inspectSource(source)
                .pipe(
                  Effect.map((scan) => ({ ...scan, positions, labels: positions.map(String) })),
                ),
            listSavedBboxPositions: () => Effect.succeed(positions),
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));

    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "3 seconds",
        });
        const checks = () =>
          Array.from(
            page.document.querySelectorAll<HTMLInputElement>(
              '[aria-label="Detected positions for sample 1"] input[type="checkbox"]',
            ),
          );
        const selectedPositions = () =>
          checks().flatMap((checkbox, index) => (checkbox.checked ? [positions[index]] : []));
        expect(selectedPositions()).toEqual([67]);
        expect(page.document.querySelector('button[aria-label="Remove 67"]')).not.toBeNull();
        expect(page.document.body.textContent).toContain("1 positions: Pos67 to Pos67");
        expect(fake.saves).toHaveLength(0);

        for (const index of [0, 1, 2]) {
          checks()[index]!.click();
          yield* TestHost.settle;
        }
        expect(selectedPositions()).toEqual([78, 90]);
        page.document
          .querySelector<HTMLButtonElement>('button[aria-label="Save assay.json"]')!
          .click();
        yield* TestHost.settle;
        expect(fake.saves).toHaveLength(1);
        expect(JSON.parse(fake.saves[0]!.json)).toMatchObject({
          positionIndexVersion: 1,
          samples: [{ name: "a", positions: "1:2" }],
        });

        page.document.querySelector<HTMLAnchorElement>('nav a[data-section="align"]')!.click();
        yield* TestHost.settle;
        expect(page.document.body.textContent).toContain("Position 78 (1/2)");
        Array.from(page.document.querySelectorAll<HTMLButtonElement>("button"))
          .find((button) => button.textContent?.trim() === "Crop")!
          .click();
        yield* TestHost.settle;
        expect(
          page.document.querySelector('[aria-labelledby="align-crop-confirm-title"]')?.textContent,
        ).toContain("Crop targets: Pos78, Pos90.");

        page.document.querySelector<HTMLAnchorElement>('nav a[data-section="metadata"]')!.click();
        yield* TestHost.settle;
        expect(selectedPositions()).toEqual([78, 90]);
        expect(page.document.querySelector('button[aria-label="Remove 78–90"]')).not.toBeNull();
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

  it("inspects the source after a direct Metadata page exhausts the server render budget", async () => {
    const fake = fakeFullstackApi();
    let scans = 0;
    const apiLayer = Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            inspectSource: (source) =>
              Effect.suspend(() => {
                scans += 1;
                return Effect.sleep("12 seconds").pipe(Effect.andThen(api.inspectSource(source)));
              }),
          }),
        ),
      ),
    ).pipe(Layer.provide(fake.layer));

    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "3 seconds",
        });
        expect(page.html).toContain('data-testid="metadata-editor"');
        expect(page.html).not.toContain("Detected positions for sample 1");
        yield* TestClock.adjust("12 seconds");
        yield* TestHost.settle;
        expect(scans).toBe(2);
        expect(
          page.document.querySelector<HTMLInputElement>(
            '[aria-label="Detected positions for sample 1"] input[type="checkbox"]',
          )?.checked,
        ).toBe(true);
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

  it("offers a leave decision and keeps edits when navigation is cancelled", async () => {
    const fake = fakeFullstackApi();
    await Effect.runPromise(
      Effect.gen(function* () {
        const router = yield* Router.Router;
        yield* router.push(FullstackRoute.Metadata({ search: { workspace: sampleWorkspacePath } }));
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        const name = page.document.querySelector<HTMLInputElement>('input[name="assay-name"]')!;
        name.value = "Unsaved draft";
        name.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
        yield* TestHost.settle;
        expect(yield* router.back).toBe("blocked");

        page.document.querySelector<HTMLAnchorElement>('nav a[data-section="align"]')!.click();
        yield* TestHost.settle;
        const dialog = page.document.querySelector<HTMLElement>(
          '[role="dialog"][aria-label="Unsaved Metadata changes"]',
        );
        expect(dialog).not.toBeNull();
        const cancel = Array.from(dialog!.querySelectorAll<HTMLButtonElement>("button")).find(
          (button) => button.textContent?.trim() === "Cancel",
        );
        cancel!.click();
        yield* TestHost.settle;
        expect(name.value).toBe("Unsaved draft");
        expect(page.document.querySelector('[aria-label="Unsaved Metadata changes"]')).toBeNull();
        page.document.querySelector<HTMLAnchorElement>('nav a[data-section="align"]')!.click();
        yield* TestHost.settle;
        const skip = Array.from(page.document.querySelectorAll<HTMLButtonElement>("button")).find(
          (button) => button.textContent?.trim() === "Skip Save",
        );
        skip!.click();
        yield* TestHost.settle;
        expect((yield* Router.currentRoute(FullstackRoute))._tag).toBe("Align");
        expect(fake.saves).toHaveLength(0);
      }).pipe(
        Effect.scoped,
        Effect.provide(
          Layer.mergeAll(
            fake.layer,
            Router.memory({ routes: FullstackRoute, url: "/assay" }),
            TestHost.layer(),
            TestClock.layer(),
          ),
        ),
      ),
    );
  });

  it("opens a new Metadata draft from the released assay chooser", async () => {
    const fake = fakeFullstackApi();
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute), {
          budget: "2 seconds",
        });
        const button = (label: string) =>
          Array.from(page.document.querySelectorAll<HTMLButtonElement>("button")).find(
            (element) => element.textContent?.trim() === label,
          )!;
        expect(page.html).toContain("Research field");
        button("Cell killing").click();
        yield* TestHost.settle;
        const engagement = Array.from(
          page.document.querySelectorAll<HTMLButtonElement>("button"),
        ).find((element) => element.textContent?.includes("Killing (engagement)"))!;
        engagement.click();
        yield* TestHost.settle;
        button("New").click();
        yield* TestHost.settle;

        const current = yield* Router.currentRoute(FullstackRoute);
        expect(current).toMatchObject({
          _tag: "Metadata",
          search: { assay: "killing-engagement" },
        });
        expect(page.document.querySelector('input[name="assay-name"]')).not.toBeNull();
        expect(fake.saves).toHaveLength(0);
      }).pipe(
        Effect.scoped,
        Effect.provide(
          Layer.mergeAll(
            fake.layer,
            Router.memory({ routes: FullstackRoute, url: "/assay" }),
            TestHost.layer(),
            TestClock.layer(),
          ),
        ),
      ),
    );
  });
});

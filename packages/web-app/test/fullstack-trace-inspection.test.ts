import { Router } from "@effect/ui";
import { ssr } from "@effect/ui/html/testing";
import { TestHost } from "@effect/ui/testing";
import { Effect, Layer } from "effect";
import { TestClock } from "effect/testing";
import { afterEach, describe, expect, it, vi } from "vite-plus/test";

import { FullstackApi } from "../src/fullstack/api";
import { FullstackApp, FullstackRoute } from "../src/fullstack/index";
import {
  fakeFullstackApi,
  sampleFrame,
  sampleWorkspacePath as root,
} from "../src/fullstack/testing/fake-api";
import {
  parseMeasurements,
  parseTraceFit,
  publishedTraces,
  readTrace,
} from "../src/fullstack/trace-inspection";
import {
  TRACE_PREVIEW_BYTES,
  type AnalysisProgress,
  type RoiFrameIndex,
} from "../src/fullstack/types";

const traces = "roi,t,area,background,sum,corrected\n";
const fits =
  "roi,baseline_intensity,onset_time,expression_rate,mrna_lifetime,protein_lifetime,success\n";
const table = traces + "0,0,2,5,8,-2\n0,6,3,2,1251,1245\n1,0,2,9,65,47\n1,6,2,15,85,55\n";
const fit = fits + "0,1.2,15.39,3,8,0,true\n1,,,,,,false\n";
const file = (name: string, kind: string) => ({
  kind,
  fileName: "Pos1/" + name,
  path: root + "/analysis/Pos1/" + name,
});
const published = (multi = false): AnalysisProgress => ({
  status: "completed",
  stage: "completed",
  progress: 100,
  requestId: "current",
  samplePositions: { A: [1], B: [2] },
  resultFiles: [
    { kind: "plot", fileName: "traces.png", path: root + "/results/A/traces.png" },
    { kind: "plot", fileName: "traces_fit.png", path: root + "/results/A/traces_fit.png" },
    file("ch1.csv", "traces"),
    ...(multi ? [file("ch3.csv", "traces")] : []),
    file("fit.csv", "analysis"),
    {
      ...file("ch1.csv", "traces"),
      path: root + "/analysis/Pos11/ch1.csv",
      fileName: "Pos11/ch1.csv",
    },
  ],
});

afterEach(() => vi.restoreAllMocks());

describe("published trace joins", () => {
  it("only accepts exact canonical manifest keys, completed runs and an unambiguous owner", () => {
    const source = published();
    expect(publishedTraces(root, source, "A", 1)).toEqual({
      channels: [{ channel: 1, path: root + "/analysis/Pos1/ch1.csv" }],
      fit: root + "/analysis/Pos1/fit.csv",
    });
    const aliased = { ...source, publishedWorkspace: root };
    expect(publishedTraces("/linked/.", aliased, "A", 1)).toEqual(
      publishedTraces(root, source, "A", 1),
    );
    expect(
      publishedTraces("/linked/.", { ...source, publishedWorkspace: "/other" }, "A", 1),
    ).toBeNull();
    const replacement = (name: string) =>
      source.resultFiles.map((result) =>
        result.kind === "traces" ? { ...result, path: name } : result,
      );
    for (const broken of [
      { ...source, status: "running" },
      { ...source, requestId: "" },
      { ...source, samplePositions: {} },
      { ...source, samplePositions: { A: [1], B: [1] } },
      { ...source, resultFiles: replacement(root + "/archive/analysis/Pos1/ch1.csv") },
      { ...source, resultFiles: replacement(root + "/analysis/Pos1/ch01.csv") },
      { ...source, resultFiles: [...source.resultFiles, file("ch1.csv", "traces")] },
      { ...source, resultFiles: [...source.resultFiles, file("fit.csv", "analysis")] },
      {
        ...source,
        resultFiles: source.resultFiles.filter(({ fileName }) => fileName !== "traces_fit.png"),
      },
    ])
      expect(publishedTraces(root, broken, "A", 1)).toBeNull();
  });
  it("requires complete, unique source-frame labels and finite native numbers", () => {
    expect(parseMeasurements(table, 0, [0, 6])).toEqual([
      { time: 0, area: 2, background: 5, sum: 8, corrected: -2 },
      { time: 6, area: 3, background: 2, sum: 1251, corrected: 1245 },
    ]);
    for (const invalid of [
      table.replace("corrected", "estimated"),
      table.replace("0,6", "0,0"),
      table.replace("0,6", "0,1"),
      table.replace("1245", "nan"),
      table.replace("1245", "0x03"),
      table.replace("1245", ""),
      table.replace("1245", "1e999"),
      traces + "0,0,2,5,8,-2\n",
      traces + "0,0,2,5,8," + "1".repeat(513),
    ])
      expect(() => parseMeasurements(invalid, 0, [0, 6])).toThrow();
    expect(() => parseMeasurements(table, 2, [0, 6])).toThrow("No measurements");
  });
  it("keeps failed, missing and ambiguous fits distinct from measured values", () => {
    expect(parseTraceFit(fit, 0, 1, false)).toEqual({ status: "success", onset: 15.39 });
    expect(parseTraceFit(fit, 1, 1, false)).toEqual({ status: "failed" });
    expect(parseTraceFit(fit, 2, 1, false)).toEqual({ status: "missing" });
    expect(parseTraceFit(fit, 0, 3, true)).toEqual({ status: "ambiguous" });
    const multi = "channel," + fits + "1,0,,,,,,false\n3,0,1,9.5,2,4,0,true\n";
    expect(parseTraceFit(multi, 0, 3, true)).toEqual({ status: "success", onset: 9.5 });
    expect(parseTraceFit(multi, 0, 1, true)).toEqual({ status: "failed" });
    for (const invalid of [
      fit.replace("true", "yes"),
      fit.replace("15.39", ""),
      fit + "0,,,,,,false\n",
      fit.replace("false", "true"),
    ])
      expect(() => parseTraceFit(invalid, 0, 1, false)).toThrow();
  });
  it("bounds both declared lengths and streamed bodies before parsing", async () => {
    const request = vi.spyOn(globalThis, "fetch");
    const selection = {
      workspace: root,
      run: "current",
      roi: 0,
      channel: 1,
      path: file("ch1.csv", "traces").path,
      fit: null,
      multi: false,
      times: [0, 6],
    };
    const responses = [
      new Response(table, { headers: { "content-length": String(TRACE_PREVIEW_BYTES + 1) } }),
      new Response(new Uint8Array(TRACE_PREVIEW_BYTES + 1)),
      new Response("", { status: 413 }),
    ];
    for (const response of responses) request.mockResolvedValueOnce(response);
    await Promise.all(
      responses.map(() =>
        expect(readTrace(selection, new AbortController().signal)).rejects.toThrow(
          "4 MiB inspector limit",
        ),
      ),
    );
  });
});

const analysisUrl = "/analysis?workspace=" + encodeURIComponent(root);
const fixtureLayer = (
  url: string,
  latest: () => AnalysisProgress,
  requests: RoiFrameIndex[] = [],
) =>
  Layer.mergeAll(
    Layer.effect(
      FullstackApi,
      FullstackApi.pipe(
        Effect.map((api) =>
          FullstackApi.of({
            ...api,
            analysisLatest: () => Effect.succeed(latest()),
            scanRoiWorkspace: () =>
              Effect.succeed({
                version: 1,
                positions: [
                  {
                    pos: 1,
                    times: [0, 6],
                    channels: [0, 1, 3],
                    zSlices: [0, 1],
                    rois: [0, 1].map((roi) => ({
                      roi,
                      x: 0,
                      y: 0,
                      w: 2,
                      h: 2,
                      fileName: "Roi" + roi + ".tif",
                    })),
                  },
                ],
              }),
            loadRoiFrame: (_, frame) => {
              requests.push(frame);
              return Effect.succeed(sampleFrame);
            },
          }),
        ),
      ),
    ).pipe(Layer.provide(fakeFullstackApi().layer)),
    Router.memory({ routes: FullstackRoute, url }),
    TestHost.layer(),
    TestClock.layer(),
  );

const enter = (doc: Document, label: string, value: string) => {
  const input = doc.querySelector<HTMLInputElement>('input[aria-label="' + label + '"]')!;
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
};
// ReadableStream and TextDecoder cross native Promise microtasks outside
// the simulated Effect clock. Drain those before asserting the next render.
const settleReads = Effect.gen(function* () {
  yield* TestHost.settle;
  yield* Effect.promise(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
  yield* TestHost.settle;
});

const openInspector = Effect.gen(function* () {
  const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
  const doc = page.document;
  doc.querySelector<HTMLButtonElement>('[data-testid="inspect-sample"]')!.click();
  yield* settleReads;
  enter(doc, "Position", "1");
  yield* settleReads;
  return doc;
});

describe("selected trace SSR and hydration", () => {
  it("uses published paths and opens the exact source frame, signal channel and Z plane", async () => {
    const reads = vi.spyOn(globalThis, "fetch").mockImplementation(async (url) => {
      const params = new URL(String(url), "http://localhost").searchParams;
      return new Response(params.get("path")?.endsWith("fit.csv") ? fit : table);
    });
    const target = await Effect.runPromise(
      Effect.gen(function* () {
        const doc = yield* openInspector;
        const corrected = () => doc.querySelector('[data-testid="trace-corrected"]')?.textContent;
        expect(
          corrected(),
          doc.querySelector('[data-testid="trace-measurement"]')?.textContent ?? "",
        ).toBe("-2");
        expect(doc.querySelector('[data-testid="trace-fit"]')?.textContent).toContain("15.4 min");
        expect(doc.querySelector('canvas[role="img"]')).not.toBeNull();
        const next = Array.from(doc.querySelectorAll("button")).find(
          (button) => button.textContent?.trim() === "Next frame",
        )!;
        next.click();
        yield* settleReads;
        expect(corrected()).toBe("1,245");
        expect(doc.querySelector('[data-testid="trace-area"]')?.textContent).toBe("3");
        expect(doc.querySelector('[data-testid="trace-background"]')?.textContent).toBe("2");
        expect(doc.querySelector('[data-testid="trace-sum"]')?.textContent).toBe("1,251");
        const link = doc.querySelector('[data-testid="open-annotate"]')!.getAttribute("href")!;
        expect(link).toContain("&pos=1&roi=0&channel=1&time=6&z=0&run=current&sample=A");
        enter(doc, "Source frame", "1");
        yield* settleReads;
        expect(corrected()).toBeUndefined();
        expect(doc.querySelector('[data-testid="open-annotate"]')).toBeNull();
        expect(reads.mock.calls.map(([url]) => String(url))).toEqual(
          ["ch1.csv", "fit.csv"].map(
            (name) =>
              "/api/files?workspace=" +
              encodeURIComponent(root) +
              "&path=" +
              encodeURIComponent(root + "/analysis/Pos1/" + name) +
              "&run=current&inspect=trace",
          ),
        );
        return link;
      }).pipe(Effect.scoped, Effect.provide(fixtureLayer(analysisUrl, published))),
    );
    const requests: RoiFrameIndex[] = [];
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        expect(page.adopted.some((path) => path.includes("AnnotateWorkspace"))).toBe(true);
        expect(requests[0]).toEqual({ pos: 1, roi: 0, channel: 1, time: 6, z: 0 });
      }).pipe(Effect.scoped, Effect.provide(fixtureLayer(target, published, requests))),
    );
  });

  it.each([
    "channel=0&time=6&z=0&run=current&sample=A",
    "channel=1&time=1&z=0&run=current&sample=A",
    "channel=1&time=6&z=1&run=current&sample=A",
    "channel=1&time=6&z=0&run=prior&sample=A",
    "channel=1&time=6&z=0&run=current&sample=B",
    "channel=1&time=6",
  ])("rejects incomplete or mismatched measured links (%s)", async (search) => {
    const requests: RoiFrameIndex[] = [];
    const url = "/annotate?workspace=" + encodeURIComponent(root) + "&pos=1&roi=0&" + search;
    await Effect.runPromise(
      Effect.gen(function* () {
        const page = yield* ssr(FullstackApp, Router.props(FullstackRoute));
        expect(page.document.body.textContent).toContain("Requested crop unavailable");
        expect(requests).toHaveLength(0);
      }).pipe(Effect.scoped, Effect.provide(fixtureLayer(url, published, requests))),
    );
  });

  it("waits for a channel choice and drops the entire readout on a 409 during the fit request", async () => {
    const reads = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(new Response(table))
      .mockResolvedValueOnce(
        new Response("channel," + fits + "1,0,1,29,3,4,0,true\n3,0,,,,,,false\n"),
      )
      .mockResolvedValueOnce(new Response(table))
      .mockResolvedValueOnce(new Response("", { status: 409 }));
    await Effect.runPromise(
      Effect.gen(function* () {
        const doc = yield* openInspector;
        expect(reads).not.toHaveBeenCalled();
        doc.querySelector<HTMLButtonElement>('[aria-label="Signal channel 3"]')!.click();
        yield* settleReads;
        expect(reads.mock.calls[0]?.[0]).toContain("ch3.csv");
        expect(doc.querySelector('[data-testid="trace-fit"]')?.textContent).toContain("Fit failed");
        expect(doc.querySelector('[data-testid="trace-corrected"]')?.textContent).toBe("-2");
        doc.querySelector<HTMLButtonElement>('[aria-label="Signal channel 1"]')!.click();
        yield* settleReads;
        expect(doc.body.textContent).toContain("Analysis changed");
        expect(doc.querySelector('[data-testid="trace-corrected"]')).toBeNull();
        expect(doc.querySelector('[data-testid="open-annotate"]')).toBeNull();
      }).pipe(Effect.scoped, Effect.provide(fixtureLayer(analysisUrl, () => published(true)))),
    );
  });

  it("cancels a superseded ROI read and forgets the loaded trace when the run changes", async () => {
    let latest = published();
    let resolveRead!: (response: Response) => void;
    const pending = new Promise<Response>((resolve) => {
      resolveRead = resolve;
    });
    const reads = vi
      .spyOn(globalThis, "fetch")
      .mockReturnValueOnce(pending)
      .mockResolvedValueOnce(new Response(table))
      .mockResolvedValueOnce(new Response(fit));
    await Effect.runPromise(
      Effect.gen(function* () {
        const doc = yield* openInspector;
        expect(reads).toHaveBeenCalledTimes(1);
        enter(doc, "ROI", "1");
        yield* settleReads;
        expect(reads.mock.calls[0]?.[1]?.signal?.aborted).toBe(true);
        expect(doc.querySelector('[data-testid="trace-corrected"]')?.textContent).toBe("47");
        resolveRead(new Response(table));
        yield* settleReads;
        expect(reads).toHaveBeenCalledTimes(3);
        expect(doc.querySelector('[data-testid="trace-fit"]')?.textContent).toContain("Fit failed");
        latest = { ...latest, status: "running", requestId: "next" };
        yield* TestClock.adjust("1500 millis");
        yield* settleReads;
        expect(doc.querySelector('[data-testid="trace-measurement"]')).toBeNull();
        expect(doc.querySelector('[data-testid="open-annotate"]')).toBeNull();
        expect(reads).toHaveBeenCalledTimes(3);
      }).pipe(Effect.scoped, Effect.provide(fixtureLayer(analysisUrl, () => latest))),
    );
  });
});

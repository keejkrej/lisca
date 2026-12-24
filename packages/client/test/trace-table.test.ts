import { Effect, Exit } from "effect";
import { FetchHttpClient, HttpClient } from "effect/http";
import { describe, expect, it, vi } from "vite-plus/test";

import { readTraceTable, TRACE_PREVIEW_BYTES } from "../src/trace-table";

const read = (fetch: typeof globalThis.fetch, run = "run+1") =>
  Effect.gen(function* () {
    const http = yield* HttpClient.HttpClient;
    return yield* readTraceTable(http, "https://example.test/api/files", "/A & B", run, "x/1.csv");
  }).pipe(
    Effect.provide(FetchHttpClient.layer),
    Effect.provideService(FetchHttpClient.Fetch, fetch),
  );

describe("published trace transport", () => {
  it("requests only the selected run and streams UTF-8 across chunks", async () => {
    const bytes = new TextEncoder().encode("a,µ");
    const request = vi.fn(
      async () =>
        new Response(
          new ReadableStream({
            start(controller) {
              controller.enqueue(bytes.slice(0, -1));
              controller.enqueue(bytes.slice(-1));
              controller.close();
            },
          }),
        ),
    );
    expect(await Effect.runPromise(read(request))).toBe("a,µ");
    expect(request).toHaveBeenCalledWith(
      new URL(
        "https://example.test/api/files?workspace=%2FA+%26+B&path=x%2F1.csv&run=run%2B1&inspect=trace",
      ),
      expect.objectContaining({ cache: "no-store", redirect: "error" }),
    );
  });

  it("rejects unpublished and superseded runs", async () => {
    const request = vi.fn(async () => new Response("", { status: 409 }));
    expect(await Effect.runPromise(Effect.flip(read(request, " ")))).toContain("Analysis changed");
    expect(request).not.toHaveBeenCalled();
    expect(await Effect.runPromise(Effect.flip(read(request)))).toContain("Analysis changed");
  });

  it("cancels a pending response body when its subscriber leaves", async () => {
    const controller = new AbortController();
    const cancelled = vi.fn();
    let started!: () => void;
    const pending = new Promise<void>((resolve) => {
      started = resolve;
    });
    const body = new ReadableStream<Uint8Array>(
      {
        pull: started,
        cancel: cancelled,
      },
      { highWaterMark: 0 },
    );
    const result = Effect.runPromiseExit(
      read(async () => new Response(body)),
      { signal: controller.signal },
    );
    await pending;
    controller.abort();
    expect(Exit.hasInterrupts(await result)).toBe(true);
    expect(cancelled).toHaveBeenCalledOnce();
  });

  it("bounds both declared lengths and streamed bodies before parsing", async () => {
    const responses = [
      new Response("short", { headers: { "content-length": String(TRACE_PREVIEW_BYTES + 1) } }),
      new Response(
        new ReadableStream({
          start(controller) {
            controller.enqueue(new Uint8Array(TRACE_PREVIEW_BYTES));
            controller.enqueue(new Uint8Array(1));
            controller.close();
          },
        }),
      ),
      new Response("", { status: 413 }),
    ];
    await Promise.all(
      responses.map(async (response) => {
        const reason = await Effect.runPromise(Effect.flip(read(async () => response)));
        expect(reason).toContain("4 MiB inspector limit");
      }),
    );
  });
});

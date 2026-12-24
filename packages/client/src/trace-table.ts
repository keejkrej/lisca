import { Effect, Stream } from "effect";
import { FetchHttpClient, HttpClient } from "effect/http";

/** Only inspector previews are capped. Full downloads remain unrestricted. */
export const TRACE_PREVIEW_BYTES = 4 * 1024 * 1024;
export const TRACE_PREVIEW_LIMIT =
  "This table exceeds the 4 MiB inspector limit. Open Result files in Expert mode for the full CSV.";
const changed = "Analysis changed. Refresh the results before inspecting this frame.";
const unreadable = "Could not read the published CSV. Refresh the results.";

/** Bind the table to its published run and interrupt the request with its subscriber. */
export const readTraceTable = (
  http: HttpClient.HttpClient,
  filesUrl: string,
  workspace: string,
  run: string,
  path: string,
) =>
  Effect.gen(function* () {
    if (!run.trim()) return yield* Effect.fail(changed);
    const response = yield* HttpClient.withScope(http).get(filesUrl, {
      urlParams: { workspace, path, run, inspect: "trace" },
    });
    if (response.status === 409) return yield* Effect.fail(changed);
    if (response.status === 413) return yield* Effect.fail(TRACE_PREVIEW_LIMIT);
    if (response.status !== 200) return yield* Effect.fail(unreadable);
    if (Number(response.headers["content-length"]) > TRACE_PREVIEW_BYTES)
      return yield* Effect.fail(TRACE_PREVIEW_LIMIT);

    // Check actual bytes even if a proxy omits or understates Content-Length.
    const decoder = new TextDecoder("utf-8", { fatal: true });
    let bytes = 0;
    let text = "";
    yield* Stream.runForEach(response.stream, (chunk) => {
      bytes += chunk.byteLength;
      if (bytes > TRACE_PREVIEW_BYTES) return Effect.fail(TRACE_PREVIEW_LIMIT);
      return Effect.try({
        try: () => {
          text += decoder.decode(chunk, { stream: true });
        },
        catch: () => unreadable,
      });
    });
    return yield* Effect.try({ try: () => text + decoder.decode(), catch: () => unreadable });
  }).pipe(
    Effect.provideService(FetchHttpClient.RequestInit, { cache: "no-store", redirect: "error" }),
    Effect.scoped,
    Effect.mapError((cause) => (typeof cause === "string" ? cause : unreadable)),
  );

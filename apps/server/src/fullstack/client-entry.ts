import { Router, type Renderer } from "@effect/ui";
import { BrowserRouter, HtmlHydrate } from "@effect/ui/html";
import { Effect, Layer } from "effect";
import { FetchHttpClient } from "effect/http";

import { FullstackApi, FullstackApp, FullstackRoute, layerFullstackHttp } from "./shared";
import { installWebMcp } from "./webmcp";

/**
 * The browser entry served as `/client.js`.
 *
 * It hydrates the same `FullstackApp` and `FullstackRoute` the Bun host
 * rendered. The server-state script is the only state it starts from; the
 * browser transport speaks the product's own JSON/binary API.
 */
const hydrate = Effect.gen(function* () {
  const container = document.getElementById("app");
  const stateElement = document.getElementById("state");
  if (container === null || stateElement === null) {
    return yield* Effect.die(new Error("The fullstack document is missing #app or #state."));
  }
  const api = yield* FullstackApi;
  yield* Effect.acquireRelease(
    Effect.sync(() => {
      const controller = new AbortController();
      void installWebMcp(api, { signal: controller.signal }).catch((cause: unknown) => {
        if (!controller.signal.aborted) console.warn("LiSCA WebMCP registration failed", cause);
      });
      return controller;
    }),
    (controller) => Effect.sync(() => controller.abort()),
  );
  const state: unknown = JSON.parse(stateElement.textContent ?? "{}");
  const root = yield* HtmlHydrate.hydrateEffect(
    FullstackApp,
    Router.props(FullstackRoute),
    container,
    state as Renderer.State,
  );
  yield* root.adopted;
  (globalThis as { liscaFullstackHydrated?: boolean }).liscaFullstackHydrated = true;
  return yield* Effect.never;
}).pipe(
  Effect.scoped,
  Effect.provide(
    Layer.mergeAll(
      layerFullstackHttp(window.location.origin).pipe(Layer.provide(FetchHttpClient.layer)),
      BrowserRouter.layer({ routes: FullstackRoute }),
    ),
  ),
);

Effect.runFork(
  hydrate.pipe(
    Effect.catch((cause) =>
      Effect.sync(() => {
        console.error("LiSCA fullstack hydration failed", cause);
      }),
    ),
  ),
);

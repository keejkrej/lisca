import { Router, Subscription } from "@effect/ui";
import { Effect, Stream } from "effect";

const warnBeforeUnload = (event: BeforeUnloadEvent) => event.preventDefault();

/** Leave decisions on stage links are handled in the editor. Browser history and reload still need a guard. */
export function guardUnsavedEdits(key: string) {
  return [
    Router.blocked(key),
    Subscription.make(
      "product-before-unload",
      Stream.callback<never>(() => {
        if (typeof window === "undefined") return Effect.void;
        window.addEventListener("beforeunload", warnBeforeUnload);
        return Effect.addFinalizer(() =>
          Effect.sync(() => window.removeEventListener("beforeunload", warnBeforeUnload)),
        );
      }),
    ),
  ];
}

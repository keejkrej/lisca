import { Route } from "@effect/ui";
import { Schema } from "effect";

/**
 * The vertical slice's routes. Everything lives under `/native-fullstack` so
 * the existing app server's `/app/*` surface keeps its behavior.
 */
export const NativeFullstackRoute = Route.union({
  Workspace: Route.make("/native-fullstack", {
    search: { workspace: Schema.optional(Schema.String) },
  }),
  NotFound: Route.make("/*"),
});

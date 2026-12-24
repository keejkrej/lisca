import { Route } from "@effect/ui";
import { ENABLED_APP_ASSAY_IDS } from "@lisca/client/app/assay-document";
import { Schema } from "effect";

const search = { workspace: Schema.optional(Schema.String) };
export const SelectableAssay = Schema.Literals(ENABLED_APP_ASSAY_IDS);

/**
 * The canonical product routes. This is the single route/base definition the
 * Bun host, the browser transport, and the hydration document share.
 */
export const PRODUCT_ROUTES = {
  assay: "/assay",
  metadata: "/metadata",
  align: "/align",
  annotate: "/annotate",
  analysis: "/analysis",
  onboarding: "/onboarding",
} as const;

const onboardingPreview = Schema.Literals(["field", "assays", "paper"]);

/** Every browser transport endpoint lives below this one prefix. */
export const API_PREFIX = "/api";

/** The Bun-built hydration bundle. */
export const CLIENT_SCRIPT_PATH = "/client.js";

/**
 * The fullstack product's routes. These are the product's own paths now that
 * the old Vite SPA is gone; `/` redirects to the assay (workspace) stage.
 */
export const FullstackRoute = Route.union(
  {
    Workspace: Route.make(PRODUCT_ROUTES.assay, { search }),
    Metadata: Route.make(PRODUCT_ROUTES.metadata, {
      search: { ...search, assay: Schema.optional(SelectableAssay) },
    }),
    Align: Route.make(PRODUCT_ROUTES.align, { search }),
    Annotate: Route.make(PRODUCT_ROUTES.annotate, {
      search: {
        ...search,
        pos: Schema.optional(Schema.String),
        roi: Schema.optional(Schema.String),
        channel: Schema.optional(Schema.String),
        time: Schema.optional(Schema.String),
        z: Schema.optional(Schema.String),
        run: Schema.optional(Schema.String),
        sample: Schema.optional(Schema.String),
      },
    }),
    Analysis: Route.make(PRODUCT_ROUTES.analysis, { search }),
    Onboarding: Route.make(PRODUCT_ROUTES.onboarding, {
      search: { preview: Schema.optional(onboardingPreview) },
    }),
    NotFound: Route.make("/*"),
  },
  Route.redirect("/", () => ({ _tag: "Workspace", params: {}, search: {} })),
);

export type FullstackRoute = typeof FullstackRoute.Type;

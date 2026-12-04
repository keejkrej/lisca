import { Command, Route, Router, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { isBasicInfoDirty, appWizardAtom } from "@lisca/client/atoms/app-ui";
import { Schema } from "effect";

import { confirmAppAnnotateLeave } from "../state/app-annotate-guard";
import { appRegistry } from "../state/app-registry";

export const AppRoute = Route.union(
  {
    Assay: Route.make("/assay"),
    Onboarding: Route.make("/onboarding"),
    Metadata: Route.make("/metadata"),
    Align: Route.make("/align"),
    Annotate: Route.make("/annotate"),
    Analysis: Route.make("/analysis"),
    HelpUs: Route.make("/help-us"),
    NotFound: Route.make("/*"),
  },
  Route.redirect("/", () => ({ _tag: "Assay", params: {}, search: {} })),
);

export type AppRouteValue = typeof AppRoute.Type;

export type AppRouteTo = "/assay" | "/metadata" | "/align" | "/annotate" | "/analysis";

export type AppAnyRouteTo = AppRouteTo | "/onboarding" | "/help-us";

const METADATA_PATH = "/metadata";

/** Unsaved Metadata only matters when leaving Metadata, not when arriving there. */
export function shouldGuardMetadataLeave(from: string, to: string, dirty: boolean): boolean {
  return dirty && from === METADATA_PATH && to !== METADATA_PATH;
}

export function appRouteForPath(path: string): AppRouteValue {
  switch (path) {
    case "/onboarding":
      return AppRoute.Onboarding();
    case "/metadata":
      return AppRoute.Metadata();
    case "/align":
      return AppRoute.Align();
    case "/annotate":
      return AppRoute.Annotate();
    case "/analysis":
      return AppRoute.Analysis();
    case "/help-us":
      return AppRoute.HelpUs();
    case "/assay":
    default:
      return AppRoute.Assay();
  }
}

export function appPathForRoute(route: AppRouteValue): AppAnyRouteTo {
  switch (route._tag) {
    case "Onboarding":
      return "/onboarding";
    case "Metadata":
      return "/metadata";
    case "Align":
      return "/align";
    case "Annotate":
      return "/annotate";
    case "Analysis":
      return "/analysis";
    case "HelpUs":
      return "/help-us";
    case "Assay":
    case "NotFound":
    default:
      return "/assay";
  }
}

export const AppNavigationSharedSchema = Schema.Struct({
  pathname: Schema.String,
  routeTag: Schema.String,
  pendingLeaveTo: Schema.NullOr(Schema.String),
});

export type AppNavigationShared = typeof AppNavigationSharedSchema.Type;

export const AppNavigationMessage = UiSchema.TaggedEnum({
  RouteChanged: { route: AppRoute },
  Navigate: {
    to: Schema.String,
    replace: Schema.optional(Schema.Boolean),
    force: Schema.optional(Schema.Boolean),
  },
  ProceedLeave: {},
  CancelLeave: {},
});

export const AppNavigationProvider = Html.component({
  name: "AppNavigationProvider",
  props: Schema.Struct({
    initialRoute: AppRoute,
  }),
  model: Schema.Struct({
    route: AppRoute,
    pendingLeaveTo: Schema.NullOr(Schema.String),
  }),
  message: AppNavigationMessage,
  shares: {
    schema: AppNavigationSharedSchema,
    value: ({ model }) => ({
      pathname: appPathForRoute(model.route),
      routeTag: model.route._tag,
      pendingLeaveTo: model.pendingLeaveTo,
    }),
    receives: ["Navigate", "ProceedLeave", "CancelLeave"],
  },
}).make({
  init: ($) => {
    const initial = $.props.initialRoute;
    if (initial._tag === "NotFound") {
      const assay = AppRoute.Assay();
      return $.set({ route: assay, pendingLeaveTo: null }).run(
        Router.replace(AppRoute, assay).pipe(Command.asNoop),
      );
    }
    return { route: initial, pendingLeaveTo: null };
  },
  update: {
    RouteChanged: ($, { route }) => {
      const resolvedRoute = route._tag === "NotFound" ? AppRoute.Assay() : route;
      const currentPath = appPathForRoute($.model.route);
      const nextPath = appPathForRoute(resolvedRoute);
      if (nextPath === currentPath) {
        return route._tag === "NotFound"
          ? $.evolve({ route: resolvedRoute }).run(
              Router.replace(AppRoute, resolvedRoute).pipe(Command.asNoop),
            )
          : $.evolve({ route: resolvedRoute });
      }
      if (
        shouldGuardMetadataLeave(
          currentPath,
          nextPath,
          isBasicInfoDirty(appRegistry.get(appWizardAtom)),
        )
      ) {
        return $.evolve({ pendingLeaveTo: nextPath }).run(
          Router.push(AppRoute, $.model.route).pipe(Command.asNoop),
        );
      }
      if (currentPath === "/annotate" && !confirmAppAnnotateLeave()) {
        return $.run(Router.push(AppRoute, $.model.route).pipe(Command.asNoop));
      }
      if (route._tag === "NotFound") {
        return $.evolve({ route: resolvedRoute, pendingLeaveTo: null }).run(
          Router.replace(AppRoute, resolvedRoute).pipe(Command.asNoop),
        );
      }
      return $.evolve({ route: resolvedRoute, pendingLeaveTo: null });
    },
    Navigate: ($, { to, replace, force }) => {
      const currentPath = appPathForRoute($.model.route);
      if (
        !force &&
        shouldGuardMetadataLeave(currentPath, to, isBasicInfoDirty(appRegistry.get(appWizardAtom)))
      ) {
        return $.evolve({ pendingLeaveTo: to });
      }
      const nextRoute = appRouteForPath(to);
      const navCmd = replace
        ? Router.replace(AppRoute, nextRoute).pipe(Command.asNoop)
        : Router.push(AppRoute, nextRoute).pipe(Command.asNoop);
      return $.evolve({ route: nextRoute, pendingLeaveTo: null }).run(navCmd);
    },
    ProceedLeave: ($) => {
      const to = $.model.pendingLeaveTo;
      if (!to) return $.evolve({ pendingLeaveTo: null });
      const nextRoute = appRouteForPath(to);
      return $.evolve({ route: nextRoute, pendingLeaveTo: null }).run(
        Router.push(AppRoute, nextRoute).pipe(Command.asNoop),
      );
    },
    CancelLeave: ($) => $.evolve({ pendingLeaveTo: null }),
  },
  subscriptions: ({ model }) => [
    Router.subscription(AppRoute, model.route, (route) =>
      AppNavigationMessage.RouteChanged({ route }),
    ),
  ],
  parts: (_p, model) => ({
    route: model.route,
    pathname: appPathForRoute(model.route),
    pendingLeaveTo: model.pendingLeaveTo,
  }),
});

import { Html } from "@effect/ui/html";
import { Schema } from "effect";

import { AppMetadataLeaveGuard } from "../components/app-metadata-leave-guard";
import { AppWorkSessionGate } from "../components/app-work-session-gate";
import {
  AppNavigationProvider,
  AppRoute,
  appRouteForPath,
  type AppRouteValue,
} from "../navigation/app-router";
import { AlignPage } from "./align";
import { AnalysisPage } from "./analysis";
import { AnnotatePage } from "./annotate";
import { AssayPage } from "./assay";
import { HelpUsPage } from "./help-us";
import { MetadataPage } from "./metadata";
import { OnboardingPage } from "./onboarding";

function readInitialAppRoute(): AppRouteValue {
  if (typeof window === "undefined") {
    return AppRoute.Assay();
  }
  const rawHash = window.location.hash;
  if (!rawHash || rawHash === "#" || rawHash === "#/") {
    return AppRoute.Assay();
  }
  const pathWithQuery = rawHash.startsWith("#") ? rawHash.slice(1) : rawHash;
  const pathname = pathWithQuery.split("?")[0] ?? "/";
  const normalized = pathname.startsWith("/") ? pathname : `/${pathname}`;
  switch (normalized) {
    case "/":
    case "/assay":
      return AppRoute.Assay();
    case "/onboarding":
    case "/metadata":
    case "/align":
    case "/annotate":
    case "/analysis":
    case "/help-us":
      return appRouteForPath(normalized);
    default:
      return AppRoute.NotFound({ params: { "*": normalized.replace(/^\//, "") } });
  }
}

export const LiscaApp = Html.component({
  name: "LiscaApp",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: Schema.Never,
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) => {
    const initialRoute = readInitialAppRoute();
    return AppNavigationProvider(h, {
      key: "app-navigation",
      props: { initialRoute },
      view: (nav) =>
        AppWorkSessionGate(h, {
          key: "app-work-session",
          children: [
            AppMetadataLeaveGuard(h, { key: "app-metadata-leave-guard" }),
            (() => {
              switch (nav.route._tag) {
                case "Onboarding":
                  return OnboardingPage(h, { key: "page-onboarding", props: {} });
                case "Metadata":
                  return MetadataPage(h, { key: "page-metadata", props: {} });
                case "Align":
                  return AlignPage(h, { key: "page-align", props: {} });
                case "Annotate":
                  return AnnotatePage(h, { key: "page-annotate", props: {} });
                case "Analysis":
                  return AnalysisPage(h, { key: "page-analysis", props: {} });
                case "HelpUs":
                  return HelpUsPage(h, { key: "page-help-us", props: {} });
                case "Assay":
                case "NotFound":
                default:
                  return AssayPage(h, { key: "page-assay", props: {} });
              }
            })(),
          ],
        }),
    });
  },
});

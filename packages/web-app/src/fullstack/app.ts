import { Command, Component, Head, Router, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { ShellServerProvider, ShellThemeProvider } from "@lisca/ui/shell";
import { Schema } from "effect";

import { IdleStageShell } from "./components/idle-stage-shell";
import { ProductExpertMode, type ProductSection } from "./components/product-shell";
import { hostControls } from "./host-controls";
import { AlignPage } from "./pages/align-page";
import { AnnotatePage } from "./pages/annotate-page";
import { AnalysisPage } from "./pages/analysis-page";
import { MetadataPage } from "./pages/metadata-page";
import { OnboardingPage } from "./pages/onboarding-page";
import { WorkspacePage } from "./pages/workspace-page";
import { FullstackRoute } from "./routes";

const AppMessage = UiSchema.TaggedEnum({
  ChangedRoute: { route: FullstackRoute },
  OpenAssay: {},
});

/**
 * The root the Bun host renders and the browser hydrates. The route is the
 * root's Model; navigation comes back through the Router Subscription, so the
 * browser client and the server use this exact definition.
 */
const FullstackAppRoot = Html.component({
  name: "FullstackApp",
  props: Schema.Struct({ route: FullstackRoute }),
  model: Schema.Struct({ route: FullstackRoute }),
  message: AppMessage,
}).make({
  init: ($) => ({ route: $.props.route }),
  update: ($, message) =>
    AppMessage.match(message, {
      ChangedRoute: ({ route }) => ({ route }),
      OpenAssay: () =>
        $.run(
          Router.push(FullstackRoute, FullstackRoute.Workspace({ search: {} })).pipe(
            Command.asNoop,
          ),
        ),
    }),
  subscriptions: ({ model }) => [
    Router.subscription(FullstackRoute, model.route, (route) => AppMessage.ChangedRoute({ route })),
  ],
  head: () => [Head.title("LiSCA")],
  view: (h, { route }) => {
    const emptyStage = (
      stage: Extract<ProductSection, "align" | "annotate" | "analysis">,
      title: string,
    ) =>
      IdleStageShell(h, {
        active: stage,
        title,
        openAssay: AppMessage.OpenAssay(),
      });

    const page = () =>
      FullstackRoute.match(route, {
        Workspace: (workspaceRoute) =>
          WorkspacePage(h, {
            key: `workspace:${workspaceRoute.search.workspace ?? ""}`,
            props: { workspacePath: workspaceRoute.search.workspace ?? null },
          }),
        Metadata: (metadataRoute) =>
          MetadataPage(h, {
            key: `metadata:${metadataRoute.search.workspace ?? metadataRoute.search.assay ?? ""}`,
            props: {
              workspacePath: metadataRoute.search.workspace ?? null,
              ...(metadataRoute.search.assay === undefined
                ? {}
                : { draftAssay: metadataRoute.search.assay }),
            },
          }),
        Align: (alignRoute) =>
          alignRoute.search.workspace === undefined
            ? emptyStage("align", "No acquisition source selected")
            : AlignPage(h, {
                key: `align:${alignRoute.search.workspace}`,
                props: { workspacePath: alignRoute.search.workspace },
              }),
        Annotate: (annotateRoute) => {
          if (annotateRoute.search.workspace === undefined) {
            return emptyStage("annotate", "No cropped workspace selected");
          }
          const parseOptionalIndex = (raw: string | undefined): number | undefined => {
            if (raw === undefined || !/^\d+$/.test(raw.trim())) return undefined;
            const value = Number(raw.trim());
            return Number.isSafeInteger(value) ? value : undefined;
          };
          const initialPos = parseOptionalIndex(annotateRoute.search.pos);
          const initialRoi = parseOptionalIndex(annotateRoute.search.roi);
          return AnnotatePage(h, {
            key: `annotate:${annotateRoute.search.workspace}:${initialPos ?? ""}:${initialRoi ?? ""}`,
            props: {
              workspacePath: annotateRoute.search.workspace,
              ...(initialPos === undefined ? {} : { initialPos }),
              ...(initialRoi === undefined ? {} : { initialRoi }),
            },
          });
        },
        Analysis: (analysisRoute) =>
          analysisRoute.search.workspace === undefined
            ? emptyStage("analysis", "No workspace selected for analysis")
            : AnalysisPage(h, {
                key: `analysis:${analysisRoute.search.workspace}`,
                props: { workspacePath: analysisRoute.search.workspace },
              }),
        Onboarding: (onboardingRoute) =>
          OnboardingPage(h, {
            key: `onboarding:${onboardingRoute.search.preview ?? "tour"}`,
            props:
              onboardingRoute.search.preview === undefined
                ? {}
                : { preview: onboardingRoute.search.preview },
          }),
        NotFound: () => h.main.class("mx-auto max-w-[52rem] p-8").children(h.h1("Page not found")),
      });

    return ShellThemeProvider(h, {
      key: "product-theme",
      props: { appId: "lisca", defaultMode: "light" },
      view: () =>
        ShellServerProvider(h, {
          key: "product-server",
          props: {},
          view: () => ProductExpertMode(h, { key: "product-expert", props: {}, view: page }),
        }),
    });
  },
});

export const FullstackApp = FullstackAppRoot.pipe(Component.provide(hostControls));

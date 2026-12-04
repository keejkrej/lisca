import { Head, Router, UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Schema } from "effect";

import { AlignPage } from "./pages/align-page";
import { AnnotatePage } from "./pages/annotate-page";
import { AnalysisPage } from "./pages/analysis-page";
import { MetadataPage } from "./pages/metadata-page";
import { WorkspacePage } from "./pages/workspace-page";
import { FullstackRoute } from "./routes";

const AppMessage = UiSchema.TaggedEnum({
  ChangedRoute: { route: FullstackRoute },
});

/**
 * The root the Bun host renders and the browser hydrates. The route is the
 * root's Model; navigation comes back through the Router Subscription, so the
 * browser client and the server use this exact definition.
 */
export const FullstackApp = Html.component({
  name: "FullstackApp",
  props: Schema.Struct({ route: FullstackRoute }),
  model: Schema.Struct({ route: FullstackRoute }),
  message: AppMessage,
}).make({
  init: ($) => ({ route: $.props.route }),
  update: ($, message) =>
    AppMessage.match(message, {
      ChangedRoute: ({ route }) => ({ route }),
    }),
  subscriptions: ({ model }) => [
    Router.subscription(FullstackRoute, model.route, (route) => AppMessage.ChangedRoute({ route })),
  ],
  head: () => [Head.titleTemplate((title) => `${title} · LiSCA`)],
  view: (h, { route }) =>
    FullstackRoute.match(route, {
      Workspace: (workspaceRoute) =>
        WorkspacePage(h, {
          key: `workspace:${workspaceRoute.search.workspace ?? ""}`,
          props: { workspacePath: workspaceRoute.search.workspace ?? null },
        }),
      Metadata: (metadataRoute) => {
        const workspacePath = metadataRoute.search.workspace;
        return workspacePath === undefined
          ? h.main
              .class("page")
              .children(
                h.header
                  .class("masthead")
                  .children(
                    h.p.class("eyebrow").children("LiSCA native fullstack"),
                    h.h1("Metadata"),
                  ),
                h.section
                  .class("card")
                  .children(
                    h.h2("Open a workspace"),
                    h.p
                      .class("status")
                      .children(
                        "Add ?workspace=<absolute path> to this page's URL. The host reads the complete assay.json and source labels through the native workspace port.",
                      ),
                  ),
              )
          : MetadataPage(h, {
              key: `metadata:${workspacePath}`,
              props: { workspacePath },
            });
      },
      Align: (alignRoute) =>
        alignRoute.search.workspace === undefined
          ? h.main.class("page").children(h.h1("Open a workspace to align"))
          : AlignPage(h, {
              key: `align:${alignRoute.search.workspace}`,
              props: { workspacePath: alignRoute.search.workspace },
            }),
      Annotate: (annotateRoute) =>
        annotateRoute.search.workspace === undefined
          ? h.main.class("page").children(h.h1("Open a workspace to annotate"))
          : AnnotatePage(h, {
              key: `annotate:${annotateRoute.search.workspace}`,
              props: { workspacePath: annotateRoute.search.workspace },
            }),
      Analysis: (analysisRoute) =>
        analysisRoute.search.workspace === undefined
          ? h.main.class("page").children(h.h1("Open a workspace to analyze"))
          : AnalysisPage(h, {
              key: `analysis:${analysisRoute.search.workspace}`,
              props: { workspacePath: analysisRoute.search.workspace },
            }),
      NotFound: () => h.main.class("page").children(h.h1("Page not found")),
    }),
});

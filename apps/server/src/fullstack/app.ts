import { Head } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Schema } from "effect";

import { NativeWorkspacePage } from "./pages/native-workspace-page";
import { NativeFullstackRoute } from "./routes";

/**
 * The slice's root. It holds the route and renders the workspace page for
 * `/native-fullstack?workspace=<path>`.
 */
export const NativeFullstackApp = Html.component({
  name: "NativeFullstackApp",
  props: Schema.Struct({ route: NativeFullstackRoute }),
  model: Schema.Struct({ route: NativeFullstackRoute }),
  message: Schema.Never,
}).make({
  init: ($) => ({ route: $.props.route }),
  update: ($) => $.model,
  head: () => [Head.titleTemplate((title) => `${title} · LiSCA`)],
  view: (h, { route }) =>
    NativeFullstackRoute.match(route, {
      Workspace: (workspaceRoute) => {
        const workspacePath = workspaceRoute.search.workspace;
        return workspacePath === undefined
          ? h.main
              .class("page")
              .children(
                h.header
                  .class("masthead")
                  .children(
                    h.p.class("eyebrow").children("LiSCA native fullstack"),
                    h.h1("Workspace preview"),
                  ),
                h.section
                  .class("card")
                  .children(
                    h.h2("Open a workspace"),
                    h.p
                      .class("status")
                      .children(
                        "Add ?workspace=<absolute path> to this page's URL. The native core reads the workspace through @lisca/native.",
                      ),
                  ),
              )
          : NativeWorkspacePage(h, {
              key: workspacePath,
              props: { workspacePath },
            });
      },
      NotFound: () => h.main.class("page").children(h.h1("Page not found")),
    }),
});

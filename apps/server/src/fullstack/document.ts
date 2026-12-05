import { HtmlServer } from "@effect/ui/html";

import { CLIENT_SCRIPT_PATH } from "./shared";

export const CLIENT_STYLESHEET_PATH = "/client.css";
export const FAVICON_PATH = "/favicon.ico";

/** What `HtmlServer.renderToHtml` returns, already escaped. */
export interface RenderedPage {
  readonly html: string;
  readonly head: string;
  readonly htmlAttributes: string;
  readonly bodyAttributes: string;
  readonly state: Parameters<typeof HtmlServer.serializeState>[0];
}

/**
 * The hydration document. `state` is the server's serialized renderer state;
 * `client.js` is the browser bundle that hydrates the same root and routes.
 */
export const renderDocument = (page: RenderedPage): string =>
  `<!doctype html>
<html data-lisca-app="lisca" ${page.htmlAttributes}>
  <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="theme-color" content="#0a0a0a" media="(prefers-color-scheme: dark)">
    <meta name="theme-color" content="#ffffff" media="(prefers-color-scheme: light)">
    <link rel="icon" href="${FAVICON_PATH}" sizes="any">
    <link rel="stylesheet" href="${CLIENT_STYLESHEET_PATH}">
    ${page.head}
  </head>
  <body ${page.bodyAttributes}>
    <div id="app">${page.html}</div>
    <script type="application/json" id="state">${HtmlServer.serializeState(page.state)}</script>
    <script type="module" src="${CLIENT_SCRIPT_PATH}"></script>
  </body>
</html>`;

import { HtmlServer } from "@effect/ui/html";

import { CLIENT_SCRIPT_PATH } from "./shared";

/** What `HtmlServer.renderToHtml` returns, already escaped. */
export interface RenderedPage {
  readonly html: string;
  readonly head: string;
  readonly htmlAttributes: string;
  readonly bodyAttributes: string;
  readonly state: Parameters<typeof HtmlServer.serializeState>[0];
}

const styles = `
:root { color-scheme: light dark; }
html, body { height: 100%; }
body { margin: 0; font: 14px/1.5 ui-sans-serif, system-ui, sans-serif; background: #ecebe6; color: #1c1c1a; }
#app { height: 100%; }
a { color: inherit; }
button, input, select { font: inherit; }
.lisca-instrument-shell { height: 100%; }
.page { max-width: 860px; margin: 0 auto; padding: 28px 20px 56px; }
.masthead { margin-bottom: 24px; }
.eyebrow { margin: 0 0 4px; font-size: 11px; font-weight: 600; letter-spacing: .08em; text-transform: uppercase; color: #6b6b66; }
h1 { margin: 0; font-size: 26px; }
h2 { margin: 0 0 12px; font-size: 16px; }
.card { background: #fff; border: 1px solid #d9d8d2; border-radius: 10px; padding: 16px 18px; margin-bottom: 12px; }
.card.error { border-color: #c0392b; background: #fdf3f2; }
.card.warning { border-color: #b8860b; background: #fdf9ec; }
.rows { display: grid; gap: 8px; margin: 0; }
.row { display: grid; grid-template-columns: 150px 1fr; gap: 12px; }
.row-label { margin: 0; color: #6b6b66; }
.row-value { margin: 0; overflow-wrap: anywhere; }
.status { margin: 0; color: #4a4a46; }
[data-slot="field"] { display: flex; flex-direction: column; gap: 4px; }
[data-slot="input"], select { border: 1px solid #cfcec8; border-radius: 5px; padding: 5px 7px; background: #fff; min-width: 0; }
[data-slot="button"] { border: 1px solid #cfcec8; border-radius: 5px; padding: 5px 10px; background: #fff; cursor: pointer; }
[data-slot="button"]:disabled { opacity: .5; cursor: not-allowed; }
[data-testid="sample-row"] { border: 1px solid #deded8; border-radius: 8px; padding: 10px; display: flex; flex-direction: column; gap: 8px; }
[data-testid="metadata-fields"], [data-testid="metadata-samples"], [data-testid="metadata-status"] { border: 1px solid #deded8; border-radius: 10px; padding: 14px; display: flex; flex-direction: column; gap: 12px; background: #fff; }
[data-testid="host-picker"] { border: 1px solid #cfcec8; border-radius: 10px; padding: 14px; background: #fff; max-width: 640px; }
[role="alert"] { color: #b03024; }
[role="status"] { color: #4a4a46; }
`;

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
    ${page.head}
    <style>${styles}</style>
  </head>
  <body ${page.bodyAttributes}>
    <div id="app">${page.html}</div>
    <script type="application/json" id="state">${HtmlServer.serializeState(page.state)}</script>
    <script type="module" src="${CLIENT_SCRIPT_PATH}"></script>
  </body>
</html>`;

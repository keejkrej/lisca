/**
 * What the slice's document shell needs from `HtmlServer.renderToHtml`.
 * `head`, the attribute strings and the body markup are already escaped by
 * the renderer.
 */
export interface RenderedPage {
  readonly html: string;
  readonly head: string;
  readonly htmlAttributes: string;
  readonly bodyAttributes: string;
}

const styles = `
:root { color-scheme: light dark; }
body { margin: 0; font: 15px/1.5 ui-sans-serif, system-ui, sans-serif; background: #f7f7f5; color: #1c1c1a; }
.page { max-width: 760px; margin: 0 auto; padding: 40px 24px 64px; }
.masthead { margin-bottom: 28px; }
.eyebrow { margin: 0 0 4px; font-size: 12px; font-weight: 600; letter-spacing: 0.08em; text-transform: uppercase; color: #6b6b66; }
h1 { margin: 0; font-size: 28px; }
h2 { margin: 0 0 16px; font-size: 17px; }
.card { background: #ffffff; border: 1px solid #deded8; border-radius: 12px; padding: 20px 22px; }
.card.error { border-color: #c0392b; background: #fdf3f2; }
.rows { display: grid; gap: 10px; margin: 0; }
.row { display: grid; grid-template-columns: 140px 1fr; gap: 12px; }
.row-label { margin: 0; color: #6b6b66; }
.row-value { margin: 0; font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
.status { margin: 0; color: #4a4a46; }
`;

/** The one document this slice serves. No client bundle: the page is SSR-only. */
export const renderDocument = (page: RenderedPage): string =>
  `<!doctype html>
<html ${page.htmlAttributes}>
  <head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">${page.head}<style>${styles}</style></head>
  <body ${page.bodyAttributes}>
${page.html}
  </body>
</html>`;

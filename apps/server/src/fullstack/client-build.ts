import { compile } from "@tailwindcss/node";
import { Scanner } from "@tailwindcss/oxide";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

interface ClientBundle {
  readonly script: string;
  readonly stylesheet: string;
  readonly icon: Uint8Array;
}

let cached: Promise<ClientBundle> | undefined;

/**
 * Bundles the shared browser entry and the product theme. Tailwind generates
 * the released utilities from their current view sources before Bun bundles
 * the CSS and its font assets.
 */
export const buildClientBundle = (): Promise<ClientBundle> => {
  cached ??= (async () => {
    const entry = fileURLToPath(new URL("./client-entry.ts", import.meta.url));
    const theme = fileURLToPath(import.meta.resolve("@lisca/web-app/app.css"));
    const base = dirname(theme);
    const compiler = await compile(await Bun.file(theme).text(), {
      base,
      from: theme,
      onDependency() {},
      shouldRewriteUrls: true,
    });
    const scanner = new Scanner({ sources: compiler.sources });
    // Bun 1.3.14 strips the quotes around the legacy woff2-variations hint.
    // Use the standard WOFF2 hint so browsers accept the variable font source.
    const css = compiler
      .build(scanner.scan())
      .replaceAll(/format\((['"])woff2-variations\1\)/g, "format(woff2)");
    const [scriptBuild, themeBuild, icon] = await Promise.all([
      Bun.build({
        entrypoints: [entry],
        naming: "client.js",
        target: "browser",
        format: "esm",
        minify: false,
        sourcemap: "none",
        define: {
          "process.env.NODE_ENV": JSON.stringify("production"),
        },
      }),
      Bun.build({
        entrypoints: [theme],
        naming: "client.css",
        loader: { ".woff2": "file" },
        plugins: [
          {
            name: "lisca-product-theme",
            setup(build) {
              build.onLoad({ filter: /[\\/]web-app[\\/]app\.css$/ }, () => ({
                contents: css,
                loader: "css",
                resolveDir: base,
              }));
            },
          },
        ],
      }),
      Bun.file(new URL("../../../../assets/brand/favicon.ico", import.meta.url)).bytes(),
    ]);
    if (!scriptBuild.success || !themeBuild.success) {
      const details = [...scriptBuild.logs, ...themeBuild.logs]
        .map((log) => log.message)
        .join("\n");
      throw new Error(`The fullstack client bundle failed to build.\n${details}`);
    }
    const script = scriptBuild.outputs.find((artifact) => artifact.path.endsWith(".js"));
    const stylesheet = themeBuild.outputs.find((artifact) => artifact.loader === "css");
    if (script === undefined || stylesheet === undefined) {
      throw new Error("The fullstack client bundle must produce JavaScript and CSS artifacts.");
    }
    const [scriptText, stylesheetText] = await Promise.all([script.text(), stylesheet.text()]);
    return { script: scriptText, stylesheet: stylesheetText, icon };
  })().catch((cause: unknown) => {
    cached = undefined;
    throw cause;
  });
  return cached;
};

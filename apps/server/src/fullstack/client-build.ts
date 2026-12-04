import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

let cached: Promise<string> | undefined;

/**
 * Bundles the browser hydration entry with Bun. The result is served as
 * `/client.js`; there is no second hand-written DOM tree.
 */
export const buildClientBundle = (): Promise<string> => {
  cached ??= (async () => {
    const directory = await mkdtemp(join(tmpdir(), "lisca-fullstack-client-"));
    try {
      const entry = fileURLToPath(new URL("./client-entry.ts", import.meta.url));
      const result = await Bun.build({
        entrypoints: [entry],
        outdir: directory,
        naming: "client.js",
        target: "browser",
        format: "esm",
        minify: false,
        sourcemap: "none",
        define: {
          "process.env.NODE_ENV": JSON.stringify("production"),
        },
      });
      if (!result.success) {
        const details = result.logs.map((log) => log.message).join("\n");
        throw new Error(`The fullstack client bundle failed to build.\n${details}`);
      }
      const output = result.outputs.find((artifact) => artifact.path.endsWith(".js"));
      if (output === undefined) {
        throw new Error("The fullstack client bundle produced no JavaScript artifact.");
      }
      return await readFile(output.path, "utf8");
    } finally {
      await rm(directory, { recursive: true, force: true });
    }
  })().catch((cause: unknown) => {
    cached = undefined;
    throw cause;
  });
  return cached;
};

import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { request as httpRequest } from "node:http";
import { Effect } from "effect";

import { buildClientBundle } from "../src/fullstack/client-build";
import { withNativeScanTimeout } from "../src/fullstack/host";
import { makeHandler } from "../src/fullstack/server";
import { fakeFullstackApi, sampleWorkspacePath } from "./support";

describe("fullstack client bundle", () => {
  let script: string;
  let server: {
    readonly fetch: (request: Request) => Promise<Response>;
    readonly dispose: () => Promise<void>;
  };

  beforeAll(async () => {
    const bundle = await buildClientBundle();
    script = bundle.script;
    const api = fakeFullstackApi();
    const built = await Effect.runPromise(
      makeHandler(api.layer, {
        clientScript: script,
        clientStylesheet: bundle.stylesheet,
        clientIcon: bundle.icon,
      }),
    );
    server = { fetch: (request) => built.handler(request), dispose: built.dispose };
  });

  afterAll(async () => {
    await server.dispose();
  });

  it("bundles the shared root and browser transport, not the native host code", () => {
    expect(script.length).toBeGreaterThan(100_000);
    expect(script).toContain("hydrateEffect");
    expect(script).toContain("BrowserRouter");
    expect(script).not.toContain("openWorkspace");
    expect(script).not.toContain("layerNativeApi");
  });

  it("serves that exact bundle at the document's module URL", async () => {
    const page = await server.fetch(
      new Request(`http://localhost/metadata?workspace=${encodeURIComponent(sampleWorkspacePath)}`),
    );
    const html = await page.text();
    expect(html).toContain('src="/client.js"');

    const response = await server.fetch(new Request("http://localhost/client.js"));
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("text/javascript");
    expect(await response.text()).toBe(script);
  });

  it("links the compiled product theme and serves its utilities and bundled font", async () => {
    const page = await server.fetch(new Request("http://localhost/assay"));
    const html = await page.text();
    expect(html).toContain('rel="stylesheet" href="/client.css"');
    expect(html).toContain('rel="icon" href="/favicon.ico"');

    const response = await server.fetch(new Request("http://localhost/client.css"));
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("text/css");
    const stylesheet = await response.text();
    expect(stylesheet).toMatch(/\.h-topbar\s*\{\s*height:\s*3\.5rem/);
    expect(stylesheet).toMatch(/\.sr-only\s*\{/);
    expect(stylesheet).toMatch(/\.w-rail\s*\{\s*width:\s*16rem/);
    expect(stylesheet).toContain("Outfit Variable");
    expect(stylesheet.match(/data:font\/woff2;base64,d09GMg/g)).toHaveLength(2);
    expect(stylesheet.match(/format\(woff2\)/g)).toHaveLength(2);
    expect(stylesheet).not.toContain('@import "tailwindcss"');

    const icon = await server.fetch(new Request("http://localhost/favicon.ico"));
    expect(icon.status).toBe(200);
    expect(icon.headers.get("content-type")).toBe("image/x-icon");
    expect((await icon.bytes()).slice(0, 4)).toEqual(Uint8Array.of(0, 0, 1, 0));
  });
});

it("extends the timeout for supported scan routes and their aliases", async () => {
  const extended: Array<[string, string, number]> = [];
  const fetch = withNativeScanTimeout(async () => new Response(null));
  const server = {
    timeout: (request: Request, seconds: number) => {
      extended.push([request.method, request.url, seconds]);
    },
  };
  const [ordinary, wrongMethod, source, alias, crop] = [
    new Request("http://localhost/client.js"),
    new Request("http://localhost/api/source", { method: "POST" }),
    new Request("http://localhost/api/source"),
    new Request("http://localhost/API//%53ource/;trace=1", { method: "HEAD" }),
    new Request("http://localhost/api/crop/inspect", { method: "POST" }),
  ] as const;
  await Promise.all(
    [ordinary, wrongMethod, source, alias, crop].map((request) => fetch(request, server)),
  );
  expect(extended).toEqual(
    [source, alias, crop].map((request) => [request.method, request.url, 120]),
  );
});

it("keeps a slow source request open while an ordinary request times out", async () => {
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    idleTimeout: 1,
    fetch: withNativeScanTimeout(async () => {
      // Bun checks idle sockets periodically rather than on a precise deadline.
      await Bun.sleep(6_000);
      return Response.json({ ok: true });
    }),
  });
  const getStatus = (path: string) =>
    new Promise<number | undefined>((resolve, reject) => {
      httpRequest(new URL(path, server.url), { agent: false }, (response) => {
        response.resume();
        resolve(response.statusCode);
      })
        .once("error", reject)
        .end();
    });
  try {
    await Promise.all([
      expect(getStatus("/client.js")).rejects.toThrow(),
      expect(getStatus("/api/source")).resolves.toBe(200),
    ]);
  } finally {
    server.stop(true);
  }
}, 18_000);

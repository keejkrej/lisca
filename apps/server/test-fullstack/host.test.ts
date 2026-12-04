import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { Effect } from "effect";

import { buildClientBundle } from "../src/fullstack/client-build";
import { makeHandler } from "../src/fullstack/server";
import { fakeFullstackApi, sampleWorkspacePath } from "./support";

describe("fullstack client bundle", () => {
  let script: string;
  let server: {
    readonly fetch: (request: Request) => Promise<Response>;
    readonly dispose: () => Promise<void>;
  };

  beforeAll(async () => {
    script = await buildClientBundle();
    const api = fakeFullstackApi();
    const built = await Effect.runPromise(makeHandler(api.layer, { clientScript: script }));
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
});

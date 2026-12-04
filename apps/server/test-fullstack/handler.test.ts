import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { Effect, Layer } from "effect";
import { FetchHttpClient } from "effect/http";

import { makeHandler } from "../src/fullstack/server";
import { FULLSTACK_HOSTNAME, startFullstackHost } from "../src/fullstack/host";
import { decodeFrame, encodeFrame } from "../src/fullstack/workspace/frame-bytes";
import { layerHttp } from "../src/fullstack/workspace/http-layer";
import { WorkspaceReader } from "../src/fullstack/workspace/port";
import { FrameUnreadable, type FrameIndex } from "../src/fullstack/workspace/report";
import { fakeReaderLayer, sampleFrame, sampleReport, sampleWorkspacePath } from "./support";

type Handler = (request: Request) => Promise<Response>;

const buildHandler = async (
  layer = fakeReaderLayer(),
): Promise<{ readonly fetch: Handler; readonly dispose: () => Promise<void> }> => {
  const { handler, dispose } = await Effect.runPromise(makeHandler(layer));
  return { fetch: (request) => handler(request), dispose };
};

const pageUrl = (workspace?: string): string =>
  workspace === undefined
    ? "http://localhost/native-fullstack"
    : `http://localhost/native-fullstack?workspace=${encodeURIComponent(workspace)}`;

describe("native fullstack SSR page", () => {
  let server: { readonly fetch: Handler; readonly dispose: () => Promise<void> };

  beforeAll(async () => {
    server = await buildHandler();
  });

  afterAll(async () => {
    await server.dispose();
  });

  it("renders the values the workspace reader returned", async () => {
    const response = await server.fetch(new Request(pageUrl(sampleWorkspacePath)));
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("text/html");
    const html = await response.text();

    // Every assertion is a value only the reader supplied.
    expect(html).toContain('data-testid="workspace-report"');
    expect(html).toContain(sampleReport.workspacePath);
    expect(html).toContain(sampleReport.stage);
    expect(html).toContain(String(sampleReport.roiCount));
    expect(html).toContain(sampleReport.alignedPositions.join(", "));
    expect(html).toContain(sampleReport.assayType ?? "");
    expect(html).toContain(sampleReport.assayName ?? "");
    expect(html).toContain(`${sampleReport.intervalSeconds} s`);
    expect(html).toContain(sampleReport.sourcePath ?? "");
    expect(html).toContain("A (positions 0-2)");
    // The slice never calls the Axum app API.
    expect(html).not.toContain("/app/");
  });

  it("answers an unreadable workspace with a typed, readable failure", async () => {
    const missing = "/data/not-a-workspace";
    const response = await server.fetch(new Request(pageUrl(missing)));
    expect(response.status).toBe(200);
    const html = await response.text();

    expect(html).toContain('data-testid="workspace-error"');
    expect(html).toContain("This workspace could not be read");
    expect(html).toContain(`not_found: workspace ${missing} does not exist`);
    // No Rust panic and no JS stack reaches the page.
    expect(html).not.toContain("panicked at");
    expect(html).not.toContain("RUST_BACKTRACE");
    expect(html).not.toContain("stack backtrace");
    expect(html).not.toMatch(/\n\s+at .+:\d+:\d+/);
  });

  it("asks for a workspace when the URL has none", async () => {
    const response = await server.fetch(new Request(pageUrl()));
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain("Open a workspace");
    expect(html).toContain("?workspace=");
  });

  it("answers an unknown path with 404", async () => {
    const response = await server.fetch(new Request("http://localhost/elsewhere"));
    expect(response.status).toBe(404);
  });
});

describe("native fullstack browser transport", () => {
  let server: { readonly fetch: Handler; readonly dispose: () => Promise<void> };

  beforeAll(async () => {
    server = await buildHandler();
  });

  afterAll(async () => {
    await server.dispose();
  });

  it("serves a workspace report as JSON", async () => {
    const response = await server.fetch(
      new Request(
        `http://localhost/native-fullstack/api/workspace?workspace=${encodeURIComponent(sampleWorkspacePath)}`,
      ),
    );
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("application/json");
    expect(await response.json()).toEqual(sampleReport);
  });

  it("serves a typed failure for an unreadable workspace", async () => {
    const missing = "/data/missing";
    const response = await server.fetch(
      new Request(
        `http://localhost/native-fullstack/api/workspace?workspace=${encodeURIComponent(missing)}`,
      ),
    );
    expect(response.status).toBe(422);
    const body = (await response.json()) as {
      readonly _tag: string;
      readonly message: string;
    };
    expect(body._tag).toBe("WorkspaceUnreadable");
    expect(body.message).toBe(`not_found: workspace ${missing} does not exist`);
  });

  it("serves a frame as raw bytes", async () => {
    const response = await server.fetch(
      new Request(
        "http://localhost/native-fullstack/api/frame?kind=nd2&path=%2Fdata%2Fsource.nd2&pos=0&channel=0&time=0&z=0",
      ),
    );
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("application/octet-stream");
    const frame = decodeFrame("/data/source.nd2", await response.arrayBuffer());
    expect(frame).toEqual(sampleFrame);
  });

  it("writes the documented LSF1 frame magic", () => {
    const encoded = encodeFrame(sampleFrame);
    expect(Array.from(encoded.slice(0, 4))).toEqual([0x4c, 0x53, 0x46, 0x31]);
    expect(decodeFrame("/data/source.nd2", encoded.buffer)).toEqual(sampleFrame);
  });

  it("round-trips the reader through the HTTP transport layer", async () => {
    const port = 0;
    const bunServer = Bun.serve({
      port,
      fetch: (request) => server.fetch(request),
    });
    const baseUrl = `http://localhost:${bunServer.port}`;
    try {
      const viaHttp = layerHttp(baseUrl).pipe(Layer.provide(FetchHttpClient.layer));
      const result = await Effect.runPromise(
        Effect.gen(function* () {
          const reader = yield* WorkspaceReader;
          const report = yield* reader.read(sampleWorkspacePath);
          const frame = yield* reader.loadFrame(
            { kind: "nd2", path: "/data/source.nd2" },
            { pos: 0, channel: 0, time: 0, z: 0 },
          );
          return { report, frame };
        }).pipe(Effect.provide(viaHttp)),
      );
      expect(result.report).toEqual(sampleReport);
      expect(result.frame).toEqual(sampleFrame);
    } finally {
      bunServer.stop(true);
    }
  });

  it("maps a transport failure back to the typed reader error", async () => {
    const port = 0;
    const bunServer = Bun.serve({
      port,
      fetch: (request) => server.fetch(request),
    });
    const baseUrl = `http://localhost:${bunServer.port}`;
    try {
      const viaHttp = layerHttp(baseUrl).pipe(Layer.provide(FetchHttpClient.layer));
      const missing = "/data/gone";
      const failure = await Effect.runPromise(
        Effect.gen(function* () {
          const reader = yield* WorkspaceReader;
          return yield* reader.read(missing);
        }).pipe(Effect.provide(viaHttp), Effect.flip),
      );
      expect(failure._tag).toBe("WorkspaceUnreadable");
      expect(failure.reason).toBe(`not_found: workspace ${missing} does not exist`);
    } finally {
      bunServer.stop(true);
    }
  });
});

describe("native fullstack frame index validation", () => {
  const indexFields = ["pos", "channel", "time", "z"] as const;
  const invalidQueryValues = [
    "NaN",
    "Infinity",
    "-Infinity",
    "1.5",
    "-1",
    "4294967296",
    "9007199254740992",
    "",
  ];
  const invalidNumbers = [
    Number.NaN,
    Number.POSITIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
    1.5,
    -1,
    4_294_967_296,
    Number.MAX_SAFE_INTEGER + 1,
  ];

  let server: { readonly fetch: Handler; readonly dispose: () => Promise<void> };
  let calls = 0;

  beforeAll(async () => {
    const layer = Layer.succeed(
      WorkspaceReader,
      WorkspaceReader.of({
        read: () => Effect.succeed(sampleReport),
        loadFrame: () => {
          calls += 1;
          return Effect.succeed(sampleFrame);
        },
      }),
    );
    server = await buildHandler(layer);
  });

  afterAll(async () => {
    await server.dispose();
  });

  beforeEach(() => {
    calls = 0;
  });

  for (const field of indexFields) {
    for (const value of invalidQueryValues) {
      it(`rejects ${field}=${JSON.stringify(value)} before it reaches the reader`, async () => {
        const params = new URLSearchParams({
          kind: "nd2",
          path: "/data/source.nd2",
          pos: "0",
          channel: "0",
          time: "0",
          z: "0",
        });
        params.set(field, value);

        const response = await server.fetch(
          new Request(`http://localhost/native-fullstack/api/frame?${params.toString()}`),
        );
        expect(response.status).toBe(422);
        const body = (await response.json()) as {
          readonly _tag: string;
          readonly message: string;
        };
        expect(body._tag).toBe("FrameUnreadable");
        expect(body.message).toContain(field);
        expect(calls).toBe(0);
      });
    }
  }

  it("accepts the largest u32 index", async () => {
    const response = await server.fetch(
      new Request(
        "http://localhost/native-fullstack/api/frame?kind=nd2&path=%2Fdata%2Fsource.nd2&pos=0&channel=0&time=0&z=4294967295",
      ),
    );
    expect(response.status).toBe(200);
    expect(calls).toBe(1);
  });

  it("rejects every invalid index in the HTTP transport before sending", async () => {
    const viaHttp = layerHttp("http://127.0.0.1:1").pipe(Layer.provide(FetchHttpClient.layer));
    const checks = indexFields.flatMap((field) =>
      invalidNumbers.map(async (value) => {
        const frame: FrameIndex = {
          pos: 0,
          channel: 0,
          time: 0,
          z: 0,
          [field]: value,
        };
        return Effect.runPromise(
          Effect.gen(function* () {
            const reader = yield* WorkspaceReader;
            return yield* reader.loadFrame({ kind: "nd2", path: "/data/source.nd2" }, frame);
          }).pipe(Effect.provide(viaHttp), Effect.flip),
        );
      }),
    );
    for (const failure of await Promise.all(checks)) {
      expect(failure).toBeInstanceOf(FrameUnreadable);
      expect(failure._tag).toBe("FrameUnreadable");
      expect(failure.reason).toContain("frame index");
    }
  });
});

describe("native fullstack host binding", () => {
  it("listens on loopback, not a wildcard address", async () => {
    const host = await startFullstackHost({ port: 0 });
    try {
      expect(host.hostname).toBe(FULLSTACK_HOSTNAME);
      expect(host.hostname).not.toBe("0.0.0.0");
      expect(host.hostname).not.toBe("::");

      const response = await fetch(`http://${host.hostname}:${host.port}/native-fullstack`);
      expect(response.status).toBe(200);
    } finally {
      await host.stop();
    }
  });
});

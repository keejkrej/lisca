import { expect, it } from "bun:test";
import { Effect } from "effect";

import { FullstackApi } from "../src/fullstack/shared";
import { installWebMcp, type WebMcpTool } from "../src/fullstack/webmcp";
import { fakeFullstackApi, sampleWorkspaceOverview, sampleWorkspacePath } from "./support";

const workspaceTool = {
  name: "workspace_status",
  title: "Workspace status",
  description: "Read the workspace stage.",
  inputSchema: {
    type: "object",
    properties: { workspace: { type: "string" } },
    required: ["workspace"],
  },
};

it("registers native catalog entries for hosted tools and calls the product API", async () => {
  const api = await Effect.runPromise(FullstackApi.pipe(Effect.provide(fakeFullstackApi().layer)));
  const controller = new AbortController();
  const registered: WebMcpTool[] = [];
  const fetchCatalog = async () =>
    Response.json([workspaceTool, { ...workspaceTool, name: "control_takeover" }]);

  await installWebMcp(api, {
    context: {
      registerTool: (tool, { signal }) => {
        registered.push(tool);
        signal.addEventListener("abort", () => registered.splice(0), { once: true });
      },
    },
    signal: controller.signal,
    fetchCatalog,
  });

  expect(registered.map(({ name }) => name)).toEqual(["workspace_status"]);
  const [tool] = registered;
  if (tool === undefined) throw new Error("Workspace status was not registered.");
  expect(tool.inputSchema).toEqual({ ...workspaceTool.inputSchema, additionalProperties: false });
  expect(tool.annotations.readOnlyHint).toBe(true);
  expect(await tool.execute({ workspace: sampleWorkspacePath })).toEqual(sampleWorkspaceOverview);
  await expect(tool.execute({ workspace: 67 })).rejects.toThrow();
  controller.abort();
  expect(registered).toEqual([]);
});

it("makes no network request when the browser lacks WebMCP", async () => {
  const api = await Effect.runPromise(FullstackApi.pipe(Effect.provide(fakeFullstackApi().layer)));
  let requests = 0;
  const fetchCatalog = async () => {
    requests += 1;
    return Response.json([]);
  };
  await installWebMcp(api, { signal: new AbortController().signal, fetchCatalog });
  expect(requests).toBe(0);
});

import { type Context, Effect, Schema } from "effect";

import {
  API_PREFIX,
  FrameIndexValueSchema,
  type FullstackApi,
  SourceDescriptorSchema,
} from "./shared";

export const WEBMCP_CATALOG_PATH = `${API_PREFIX}/webmcp`;

const toolDescriptor = Schema.Struct({
  name: Schema.String,
  title: Schema.String,
  description: Schema.String,
  inputSchema: Schema.Record(Schema.String, Schema.Unknown),
});

type ToolDescriptor = typeof toolDescriptor.Type;
type ProductApi = Context.Service.Shape<typeof FullstackApi>;

export interface WebMcpTool extends ToolDescriptor {
  readonly annotations: { readonly readOnlyHint: true; readonly untrustedContentHint: true };
  readonly execute: (
    input: unknown,
    options?: { readonly signal: AbortSignal },
  ) => Promise<unknown>;
}

interface WebMcpContext {
  readonly registerTool: (
    tool: WebMcpTool,
    options: { readonly signal: AbortSignal },
  ) => void | Promise<void>;
  readonly waitForToolsUntil?: (registration: Promise<void>) => void;
}

const tool =
  <Input>(
    schema: Schema.Decoder<Input>,
    execute: (api: ProductApi, input: Input) => Effect.Effect<unknown, { readonly reason: string }>,
  ) =>
  (api: ProductApi, input: unknown) =>
    Schema.decodeUnknownEffect(schema, { onExcessProperty: "error" })(input).pipe(
      Effect.flatMap((parsed) =>
        execute(api, parsed).pipe(Effect.mapError((error) => new Error(error.reason))),
      ),
    );

const nonempty = Schema.String.check(Schema.isMinLength(1));
const workspace = Schema.Struct({ workspace: nonempty });
const request = Schema.Struct({ requestId: nonempty });

// Reuse the native discovery metadata and route only the read-only workflow
// operations already supported by the hosted product API and its root policy.
const hostedTools = new Map(
  Object.entries({
    workspace_status: tool(workspace, (api, input) => api.readWorkspace(input.workspace)),
    crop_inspect: tool(
      Schema.Struct({
        workspacePath: nonempty,
        source: SourceDescriptorSchema,
        pos: FrameIndexValueSchema,
      }),
      (api, input) => api.inspectCropPosition(input),
    ),
    crop_progress: tool(request, (api, input) => api.cropProgress(input.requestId)),
    crop_latest: tool(workspace, (api, input) => api.cropLatest(input.workspace)),
    analysis_progress: tool(request, (api, input) => api.analysisProgress(input.requestId)),
    analysis_latest: tool(workspace, (api, input) => api.analysisLatest(input.workspace)),
    analysis_results: tool(workspace, (api, input) => api.analysisResults(input.workspace)),
    analysis_manifest: tool(workspace, (api, input) => api.analysisManifest(input.workspace)),
    roi_workspace_scan: tool(workspace, (api, input) => api.scanRoiWorkspace(input.workspace)),
    labels_list: tool(workspace, (api, input) => api.listAnnotationLabels(input.workspace)),
    task_list: tool(Schema.Struct({}), (api) => api.listTasks()),
    task_get: tool(Schema.Struct({ taskId: nonempty }), (api, input) => api.task(input.taskId)),
  }),
);

export const hostedWebMcpTools = (catalog: unknown): ReadonlyArray<ToolDescriptor> =>
  Schema.decodeUnknownSync(Schema.Array(toolDescriptor))(catalog).filter(({ name }) =>
    hostedTools.has(name),
  );

/** Register optional browser tools for the lifetime of the hydrated page. */
export const installWebMcp = (
  api: ProductApi,
  options: {
    readonly signal: AbortSignal;
    readonly context?: WebMcpContext;
    readonly fetchCatalog?: (path: string, options: { signal: AbortSignal }) => Promise<Response>;
  },
): Promise<void> => {
  const context =
    options.context ??
    (typeof document === "undefined"
      ? undefined
      : (document as Document & { readonly modelContext?: WebMcpContext }).modelContext);
  if (typeof context?.registerTool !== "function" || options.signal.aborted) {
    return Promise.resolve();
  }

  const controller = new AbortController();
  const signal = AbortSignal.any([options.signal, controller.signal]);
  const register = async () => {
    const response = await (options.fetchCatalog ?? fetch)(WEBMCP_CATALOG_PATH, { signal });
    if (!response.ok) throw new Error(`WebMCP catalog request failed (${response.status}).`);

    await Promise.all(
      hostedWebMcpTools(await response.json()).map(async (descriptor) => {
        signal.throwIfAborted();
        const run = hostedTools.get(descriptor.name);
        if (run === undefined) return;
        await context.registerTool(
          {
            ...descriptor,
            inputSchema: { ...descriptor.inputSchema, additionalProperties: false },
            annotations: { readOnlyHint: true, untrustedContentHint: true },
            async execute(input, call) {
              const callSignal = call?.signal ? AbortSignal.any([signal, call.signal]) : signal;
              callSignal.throwIfAborted();
              return Effect.runPromise(run(api, input), { signal: callSignal });
            },
          },
          { signal },
        );
      }),
    );
  };

  const registration = register().catch((error: unknown) => {
    controller.abort();
    throw error;
  });
  context.waitForToolsUntil?.(registration);
  return registration;
};

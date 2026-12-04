import { frameContent, maskContent } from "./content.ts";
import { callProductApi } from "./http.ts";
import { operationDescription } from "./descriptions.ts";
import type { ContrastWindow, FramePixels } from "./images.ts";
import { isFramePayloadOperation, isMaskPayloadOperation } from "./routing.ts";
import type { ContractTool } from "./openapi.ts";
import type { LiscaTool } from "./tool.ts";
import { errorFrom, jsonResult } from "./tool.ts";

/** Base64 fields rendered as viewable images next to the JSON summary. */
const MASK_FIELD = "maskBase64Png";

/**
 * Turn the HttpApi contract into MCP tools. Tool input schema = the operation's
 * query parameters + request body.
 */
export function contractLiscaTools(toolDefs: ContractTool[]): LiscaTool[] {
  return toolDefs.map((toolDef) => ({
    name: toolDef.name,
    title: toolDef.operationId,
    description: operationDescription(
      toolDef.operationId,
      toolDef.method,
      toolDef.path,
      toolDef.products,
    ),
    inputSchema: toolDef.inputSchema,
    handler: async (args) => {
      try {
        const query = pick(args, toolDef.queryNames);
        const body = toolDef.method === "GET" ? undefined : omit(args, toolDef.queryNames);
        const result = await callProductApi(toolDef.method, toolDef.path, { query, body });
        return contractResult(toolDef, body, result);
      } catch (cause) {
        return errorFrom(cause);
      }
    },
  }));
}

function contractResult(toolDef: ContractTool, requestBody: unknown, result: unknown) {
  if (isFramePayloadOperation(toolDef.operationId) && isFrameResult(result)) {
    const contrast = (requestBody as { contrast?: ContrastWindow | null } | undefined)?.contrast;
    const { content } = frameContent(result, contrast);
    return { content };
  }
  if (isMaskPayloadOperation(toolDef.operationId) && result && typeof result === "object") {
    const { content } = maskContent(result as Record<string, unknown>, MASK_FIELD);
    return { content };
  }
  return jsonResult(result);
}

function isFrameResult(value: unknown): value is FramePixels & Record<string, unknown> {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const record = value as Record<string, unknown>;
  return (
    typeof record.dataBase64 === "string" &&
    typeof record.width === "number" &&
    typeof record.height === "number" &&
    typeof record.pixelType === "string"
  );
}

function pick(source: Record<string, unknown>, names: string[]): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const name of names) {
    if (source[name] !== undefined) {
      out[name] = source[name];
    }
  }
  return out;
}

function omit(source: Record<string, unknown>, names: string[]): Record<string, unknown> {
  const drop = new Set(names);
  const out: Record<string, unknown> = {};
  for (const [name, value] of Object.entries(source)) {
    if (!drop.has(name)) {
      out[name] = value;
    }
  }
  return out;
}

import path from "node:path";

/** The single LiSCA product this MCP server can drive. */
export type ProductId = "lisca";

export const PRODUCTS: readonly ProductId[] = ["lisca"] as const;

export const PRODUCT_TITLES: Record<ProductId, string> = {
  lisca: "LiSCA",
};

/** JSON API port of the LiSCA app server (ADR-0002). The public web dev port is
 * this plus 1000 (18767 via `scripts/serve.ts`). */
export const DEFAULT_PORT = 19767;

/** Cargo package (`apps/server`) and binary that serve the JSON API. */
export const SERVER_PACKAGE = "lisca-app";
export const SERVER_BINARY = "lisca-server";

/** Repo root this server operates on. Defaults to the monorepo it lives in. */
export function repoRoot(): string {
  const override = process.env.LISCA_REPO_ROOT;
  if (override) {
    return path.resolve(override);
  }
  return path.resolve(import.meta.dirname, "..", "..", "..");
}

export function productPort(): number {
  const raw = process.env.LISCA_MCP_PORT;
  const parsed = raw === undefined ? NaN : Number(raw);
  return Number.isInteger(parsed) && parsed > 0 && parsed < 65536 ? parsed : DEFAULT_PORT;
}

export function mcpHost(): string {
  return process.env.LISCA_MCP_HOST ?? "127.0.0.1";
}

/** Base URL of the LiSCA app's JSON API server. */
export function productBaseUrl(): string {
  const override = process.env.LISCA_MCP_URL;
  if (override) {
    return override.replace(/\/+$/, "");
  }
  return `http://${mcpHost()}:${productPort()}`;
}

/** Path to the canonical OpenAPI document that describes every JSON route. */
export function openApiPath(): string {
  return (
    process.env.LISCA_MCP_OPENAPI ?? path.join(repoRoot(), "packages", "contracts", "openapi.json")
  );
}

/**
 * Bearer access token for guarded routes (profile sign-out, wizard memory).
 * Get one with `profile_create_profile` / `profile_sign_in_profile`, or set
 * `LISCA_MCP_PROFILE_TOKEN` so every call is authorized automatically.
 */
export function profileToken(): string | undefined {
  return process.env.LISCA_MCP_PROFILE_TOKEN || undefined;
}

/** Port the MCP server itself listens on in remote (Streamable HTTP) mode.
 * Unset means stdio mode, the default for locally spawned agents. */
export function httpPort(): number | undefined {
  const parsed = Number(process.env.LISCA_MCP_HTTP_PORT);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : undefined;
}

/** Interface the remote MCP endpoint binds to. Loopback by default; containers
 * set 0.0.0.0 (or their container IP) to expose the endpoint. */
export function httpHost(): string {
  return process.env.LISCA_MCP_HTTP_HOST ?? "127.0.0.1";
}

/** URL path the remote MCP endpoint serves. */
export function httpPath(): string {
  return process.env.LISCA_MCP_HTTP_PATH ?? "/mcp";
}

/**
 * Bearer token guarding the remote MCP endpoint itself (not the app API).
 * Set `LISCA_MCP_HTTP_TOKEN` whenever the endpoint is reachable off-loopback.
 */
export function httpToken(): string | undefined {
  return process.env.LISCA_MCP_HTTP_TOKEN || undefined;
}

/**
 * True when the app base URL points at this machine, so spawning and stopping
 * app binaries here actually manages that endpoint. Remote deployments
 * (containers, LAN hosts) are managed with deployment tooling.
 */
export function isLoopbackTarget(url: string): boolean {
  try {
    const { hostname } = new URL(url);
    const host = hostname.replace(/^\[|\]$/g, "");
    return (
      host === "localhost" ||
      host === "::1" ||
      host === "0:0:0:0:0:0:0:1" ||
      /^127(\.\d{1,3}){0,3}$/.test(host)
    );
  } catch {
    return false;
  }
}

/** Default timeout for one JSON API call. Smart tools load ONNX models, so keep it generous. */
export function requestTimeoutMs(): number {
  const parsed = Number(process.env.LISCA_MCP_TIMEOUT_MS);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : 120_000;
}

/** Where server_start/server_stop keep pidfiles and server logs. */
export function mcpStateDir(): string {
  return path.join(repoRoot(), "target", "mcp");
}

/**
 * Path to a cargo target binary (release or debug), without existence checks.
 * Cargo writes `<name>.exe` on Windows, so the suffix has to follow the host.
 */
export function targetBinary(name: string, release: boolean): string {
  const file = process.platform === "win32" ? `${name}.exe` : name;
  return path.join(repoRoot(), "target", release ? "release" : "debug", file);
}

export function isProductId(value: unknown): value is ProductId {
  return typeof value === "string" && (PRODUCTS as readonly string[]).includes(value);
}

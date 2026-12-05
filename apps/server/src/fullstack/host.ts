import { Effect } from "effect";
import { FindMyWay } from "effect/http";

import { buildClientBundle } from "./client-build";
import { makeHandler } from "./server";
import { layerNativeApi } from "./native-api";
import { API_PREFIX } from "./shared";

export const DEFAULT_FULLSTACK_PORT = 18867;

/**
 * This host reads arbitrary workspace paths from its own machine, so it must
 * never listen on a wildcard address. There is deliberately no option to
 * change this host.
 */
export const FULLSTACK_HOSTNAME = "127.0.0.1";

const nativeScanRoutes = FindMyWay.make<true>();
nativeScanRoutes.on(["GET", "HEAD"], `${API_PREFIX}/source`, true);
nativeScanRoutes.on(["GET", "HEAD"], `${API_PREFIX}/frame`, true);
nativeScanRoutes.on("POST", `${API_PREFIX}/align/detect`, true);
nativeScanRoutes.on("POST", `${API_PREFIX}/crop/inspect`, true);
nativeScanRoutes.on("POST", `${API_PREFIX}/crop/start`, true);
nativeScanRoutes.on("POST", `${API_PREFIX}/analysis/start`, true);

export const withNativeScanTimeout =
  (handler: (request: Request) => Promise<Response>) =>
  (request: Request, server: Pick<Bun.Server<unknown>, "timeout">): Promise<Response> => {
    // Authorizing and inspecting a mounted source can take many filesystem reads.
    if (nativeScanRoutes.find(request.method, request.url) !== undefined) {
      server.timeout(request, 120);
    }
    return handler(request);
  };

export interface FullstackHost {
  readonly hostname: string;
  readonly port: number;
  readonly stop: () => Promise<void>;
}

/**
 * Starts the isolated Bun host for the fullstack product.
 *
 * It serves the hydrated page, its browser transport, and the real client
 * bundle built from the shared root and routes.
 */
export const startFullstackHost = async (options?: {
  readonly port?: number;
}): Promise<FullstackHost> => {
  const port =
    options?.port ?? Number(process.env["LISCA_FULLSTACK_PORT"] ?? DEFAULT_FULLSTACK_PORT);
  const {
    script: clientScript,
    stylesheet: clientStylesheet,
    icon: clientIcon,
  } = await buildClientBundle();
  const { handler, dispose } = await Effect.runPromise(
    makeHandler(layerNativeApi, { clientScript, clientStylesheet, clientIcon }),
  );
  const server = Bun.serve({
    hostname: FULLSTACK_HOSTNAME,
    port,
    fetch: withNativeScanTimeout(handler),
  });
  return {
    hostname: server.hostname ?? FULLSTACK_HOSTNAME,
    port: server.port ?? port,
    stop: async () => {
      server.stop(true);
      await dispose();
    },
  };
};

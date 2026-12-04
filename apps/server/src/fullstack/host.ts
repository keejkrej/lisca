import { Effect } from "effect";

import { buildClientBundle } from "./client-build";
import { makeHandler } from "./server";
import { layerNativeApi } from "./native-api";

export const DEFAULT_FULLSTACK_PORT = 18867;

/**
 * This host reads arbitrary workspace paths from its own machine, so it must
 * never listen on a wildcard address. There is deliberately no option to
 * change this host.
 */
export const FULLSTACK_HOSTNAME = "127.0.0.1";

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
  const clientScript = await buildClientBundle();
  const { handler, dispose } = await Effect.runPromise(
    makeHandler(layerNativeApi, { clientScript }),
  );
  const server = Bun.serve({
    hostname: FULLSTACK_HOSTNAME,
    port,
    fetch: (request) => handler(request),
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

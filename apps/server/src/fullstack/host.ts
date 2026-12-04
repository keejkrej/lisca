import { Effect } from "effect";

import { makeHandler } from "./server";
import { layerNative } from "./workspace/native-layer";

export const DEFAULT_FULLSTACK_PORT = 18867;

/**
 * This preview reads arbitrary workspace paths from its own machine, so it
 * must never listen on a wildcard address. There is deliberately no option to
 * change this host.
 */
export const FULLSTACK_HOSTNAME = "127.0.0.1";

export interface FullstackHost {
  readonly hostname: string;
  readonly port: number;
  readonly stop: () => Promise<void>;
}

/**
 * Starts the isolated Bun host for the native fullstack slice.
 *
 * The host serves only `/native-fullstack` and its transport; the Axum
 * server keeps the existing app surface on its own port.
 */
export const startFullstackHost = async (options?: {
  readonly port?: number;
}): Promise<FullstackHost> => {
  const port =
    options?.port ?? Number(process.env["LISCA_FULLSTACK_PORT"] ?? DEFAULT_FULLSTACK_PORT);
  const { handler, dispose } = await Effect.runPromise(makeHandler(layerNative));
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

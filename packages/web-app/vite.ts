import tailwindcss from "@tailwindcss/vite";
import { createReadStream, existsSync, statSync } from "node:fs";
import { createRequire } from "node:module";
import { join, normalize, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  createLogger,
  defineConfig,
  type Logger,
  type PluginOption,
  type ProxyOptions,
  type UserConfig,
} from "vite";

const require = createRequire(fileURLToPath(new URL(".", import.meta.url)));
const {
  LISCA_API_PROXY_PREFIXES,
  liscaDevBackendPort,
  LISCA_DEV_BACKEND_PORT_OFFSET,
} = require("../../scripts/lisca-dev-ports.cjs");
const {
  isBenignDevProxyError,
  isBenignProxySocketError,
} = require("../../scripts/lisca-dev-proxy-shared.cjs");

export { liscaDevBackendPort, LISCA_DEV_BACKEND_PORT_OFFSET };

const brandPublicDir = resolve(fileURLToPath(new URL(".", import.meta.url)), "../../assets/brand");
const modelsDir = resolve(fileURLToPath(new URL(".", import.meta.url)), "../../models");

function contentTypeForPath(path: string): string {
  if (path.endsWith(".json")) return "application/json";
  if (path.endsWith(".onnx")) return "application/octet-stream";
  return "application/octet-stream";
}

function liscaModelsPlugin(): PluginOption {
  return {
    name: "lisca-models",
    configureServer(server) {
      server.middlewares.use("/models", (req, res, next) => {
        const requestPath = req.url?.split("?")[0] ?? "";
        if (!requestPath || requestPath.includes("..")) {
          next();
          return;
        }

        const filePath = normalize(join(modelsDir, requestPath));
        if (!filePath.startsWith(modelsDir) || !existsSync(filePath)) {
          next();
          return;
        }

        const stats = statSync(filePath);
        if (!stats.isFile()) {
          next();
          return;
        }

        res.statusCode = 200;
        res.setHeader("Content-Type", contentTypeForPath(filePath));
        res.setHeader("Content-Length", String(stats.size));
        const stream = createReadStream(filePath);
        stream.on("error", (error) => {
          if (isBenignProxySocketError(error)) {
            if (!res.writableEnded) res.end();
            return;
          }
          next(error);
        });
        res.on("close", () => {
          stream.destroy();
        });
        stream.pipe(res).on("error", (error) => {
          if (isBenignProxySocketError(error)) {
            stream.destroy();
          }
        });
      });
    },
  };
}

function createLiscaDevLogger(): Logger {
  const logger = createLogger();
  const logError = logger.error.bind(logger);
  logger.error = (message, options) => {
    const value: unknown = message;
    const text =
      typeof value === "string"
        ? value
        : value instanceof Error
          ? `${value.message}\n${value.stack ?? ""}`
          : String(value);
    if (isBenignDevProxyError(text)) return;
    logError(message, options);
  };
  return logger;
}

function liscaDevProxy(backendPort: number): Record<string, ProxyOptions> {
  const target = `http://127.0.0.1:${backendPort}`;
  const proxy: Record<string, ProxyOptions> = {};
  for (const prefix of LISCA_API_PROXY_PREFIXES) {
    proxy[prefix] = {
      target,
      changeOrigin: true,
      configure: (proxyServer) => {
        proxyServer.on("error", (error, _req, res) => {
          if (!isBenignProxySocketError(error)) return;
          if (res && "writableEnded" in res && !res.writableEnded) {
            res.end();
          }
        });
        proxyServer.on("proxyReqWs", (_proxyReq, _req, socket) => {
          socket.on("error", (error) => {
            if (!isBenignProxySocketError(error)) return;
          });
        });
      },
    };
  }
  return proxy;
}

/**
 * Shared Vite configuration for the LiSCA web app. The app supplies the public
 * dev port (18767); API traffic is proxied to the Rust backend on port + 1000.
 */
export function createLiscaViteConfig(options: {
  port: number;
  base?: string;
  backendPort?: number;
  /** Fail instead of moving to the next port. Browser mock uses this so the printed URL stays put. */
  strictPort?: boolean;
  /** Open the dev URL in a browser. Browser mock uses this; ordinary dev does not. */
  open?: boolean;
  /** Extra Vite plugins from the app. Untyped so app tsc does not compare two Vite copies. */
  plugins?: readonly unknown[];
}): UserConfig {
  const backendPort = options.backendPort ?? liscaDevBackendPort(options.port);
  const extraPlugins = (options.plugins ?? []) as PluginOption[];
  const tailwindPlugin = tailwindcss() as unknown as PluginOption;

  return defineConfig({
    base: options.base ?? (process.env.VITE_DESKTOP === "1" ? "./" : "/"),
    publicDir: brandPublicDir,
    customLogger: createLiscaDevLogger(),
    build: {
      rolldownOptions: {
        output: {
          strictExecutionOrder: true,
        },
      },
    },
    plugins: [...extraPlugins, tailwindPlugin, liscaModelsPlugin()],
    server: {
      host: true,
      port: options.port,
      strictPort: options.strictPort ?? false,
      open: options.open ?? false,
      proxy: liscaDevProxy(backendPort),
    },
  });
}

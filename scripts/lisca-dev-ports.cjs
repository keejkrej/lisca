/** @typedef {{ publicPort: number; backendPort: number }} LiscaDevPorts */

const LISCA_DEV_BACKEND_PORT_OFFSET = 1000;

/** API path prefixes proxied from the dev UI server (Vite) to the Rust backend. */
const LISCA_API_PROXY_PREFIXES = [
  "/fs",
  "/align",
  "/annotate",
  "/app",
  "/profile",
  "/memory",
  "/tasks",
];

/** @type {Record<"lisca" | "mock", LiscaDevPorts>} */
const LISCA_APP_PORTS = {
  lisca: { publicPort: 18767, backendPort: 18767 + LISCA_DEV_BACKEND_PORT_OFFSET },
  // Real LiSCA web + server, opened on a fixture workspace. Not a desktop product.
  mock: { publicPort: 18777, backendPort: 18777 + LISCA_DEV_BACKEND_PORT_OFFSET },
};

function liscaDevBackendPort(publicPort) {
  return publicPort + LISCA_DEV_BACKEND_PORT_OFFSET;
}

module.exports = {
  LISCA_DEV_BACKEND_PORT_OFFSET,
  LISCA_API_PROXY_PREFIXES,
  LISCA_APP_PORTS,
  liscaDevBackendPort,
};

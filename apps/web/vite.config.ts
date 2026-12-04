import { createRequire } from "node:module";

import { createLiscaViteConfig } from "@lisca/web-app/vite";

const require = createRequire(import.meta.url);
const { LISCA_APP_PORTS } = require("../../scripts/lisca-dev-ports.cjs") as {
  LISCA_APP_PORTS: {
    lisca: { publicPort: number; backendPort: number };
    mock: { publicPort: number; backendPort: number };
  };
};

/** `vite --mode mock` (`pnpm dev:mock`) pins the mock ports and opens the browser. */
export default ({ mode }: { mode: string }) => {
  const mock = mode === "mock";
  const ports = mock ? LISCA_APP_PORTS.mock : LISCA_APP_PORTS.lisca;
  return createLiscaViteConfig({
    port: ports.publicPort,
    backendPort: ports.backendPort,
    strictPort: mock,
    open: mock,
  });
};

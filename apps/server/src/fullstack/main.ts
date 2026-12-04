import { startFullstackHost } from "./host";
import { PRODUCT_ROUTES } from "./shared";

const host = await startFullstackHost();

console.log(
  `LiSCA native fullstack on http://${host.hostname}:${host.port}${PRODUCT_ROUTES.assay}?workspace=<path>`,
);
console.log(
  `Metadata: http://${host.hostname}:${host.port}${PRODUCT_ROUTES.metadata}?workspace=<path>`,
);

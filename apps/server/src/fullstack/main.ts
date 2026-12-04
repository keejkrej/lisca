import { startFullstackHost } from "./host";

const host = await startFullstackHost();

console.log(
  `LiSCA native fullstack on http://${host.hostname}:${host.port}/native-fullstack?workspace=<path>`,
);

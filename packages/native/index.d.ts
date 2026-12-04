// Hand-written loader surface. The generated Node-API declarations live in
// ./binding.d.ts (produced by `pnpm --filter @lisca/native build`).

export * from "./binding";

import * as binding from "./binding";

declare const native: typeof binding;
export default native;

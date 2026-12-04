import { createAlignerFrameLoader } from "@lisca/client/frame-loader";

const loader = createAlignerFrameLoader({
  spanName: "app-web.load-frame",
});

export const { loadFrameEffect, effectErrorMessage } = loader;

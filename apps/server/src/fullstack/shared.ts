/**
 * One adapter seam from the Bun host to the shared product. The browser and the
 * server import the same `@lisca/web-app` sources; this module keeps that
 * cross-package integration visible in one place instead of scattering deep
 * relative imports through every route and test.
 */
export * from "@lisca/web-app/fullstack";

import { loadNativeModule, resolveLibraryPath } from "./resolve-library.cjs";

const native = loadNativeModule(resolveLibraryPath());

/** Version of the exposed native operation surface. */
export const interfaceVersion = native.interfaceVersion;
export const openWorkspace = native.openWorkspace;
export const inspectSource = native.inspectSource;
export const loadFrame = native.loadFrame;
export const detectGrid = native.detectGrid;

export default native;

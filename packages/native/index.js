import { loadNativeModule, resolveLibraryPath } from "./resolve-library.cjs";

const native = loadNativeModule(resolveLibraryPath());

/** Version of the exposed native operation surface. */
export const interfaceVersion = native.interfaceVersion;
/** Native MCP tool descriptors as JSON for browser WebMCP discovery. */
export const webMcpToolDescriptors = native.webMcpToolDescriptors;
// Workspace / assay
export const openWorkspace = native.openWorkspace;
export const readAssay = native.readAssay;
export const saveAssay = native.saveAssay;
// Source / frames
export const inspectSource = native.inspectSource;
export const loadFrame = native.loadFrame;
// Alignment
export const detectGrid = native.detectGrid;
export const loadAlignState = native.loadAlignState;
export const saveBbox = native.saveBbox;
export const listSavedBboxPositions = native.listSavedBboxPositions;
export const outputPaths = native.outputPaths;
export const roiPosExists = native.roiPosExists;
export const inspectCropPosition = native.inspectCropPosition;
// Annotate
export const scanRoiWorkspace = native.scanRoiWorkspace;
export const listAnnotationLabels = native.listAnnotationLabels;
export const saveAnnotationLabels = native.saveAnnotationLabels;
export const loadRoiFrame = native.loadRoiFrame;
export const loadRoiAnnotation = native.loadRoiAnnotation;
export const saveRoiAnnotation = native.saveRoiAnnotation;
export const smartSegment = native.smartSegment;
// Analysis
export const analysisManifest = native.analysisManifest;
export const workspaceAnalysisManifest = native.workspaceAnalysisManifest;
export const startAnalysis = native.startAnalysis;
export const analysisProgress = native.analysisProgress;
export const analysisLatest = native.analysisLatest;
export const analysisResults = native.analysisResults;
export const cancelAnalysis = native.cancelAnalysis;
// Tasks
export const listTasks = native.listTasks;
export const task = native.task;
export const step = native.step;
export const cancelTask = native.cancelTask;
export const dismissTask = native.dismissTask;
export const cancelStep = native.cancelStep;
export const retryStep = native.retryStep;
// Crop
export const startCrop = native.startCrop;
export const cropProgress = native.cropProgress;
export const cropLatest = native.cropLatest;
export const cancelCrop = native.cancelCrop;
export const retryCropPosition = native.retryCropPosition;
// Label-free inference
export const inferenceHealth = native.inferenceHealth;
export const configureInference = native.configureInference;
export const listReferenceSets = native.listReferenceSets;
export const buildReferences = native.buildReferences;
export const classify = native.classify;

export default native;

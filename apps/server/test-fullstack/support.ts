import { Effect, Layer } from "effect";

import { WorkspaceReader } from "../src/fullstack/workspace/port";
import {
  FrameUnreadable,
  WorkspaceUnreadable,
  type LoadedFrame,
  type WorkspaceReport,
} from "../src/fullstack/workspace/report";

export const sampleWorkspacePath = "/data/demo-workspace";

export const sampleReport: WorkspaceReport = {
  workspacePath: sampleWorkspacePath,
  stage: "cropped",
  assayType: "transfection",
  assayName: "Demo assay",
  assayError: null,
  intervalSeconds: 300,
  samples: [
    {
      name: "A",
      positions: "0-2",
      segmentationChannel: 0,
      signalChannels: [1],
    },
  ],
  sourceKind: "nd2",
  sourcePath: "/data/source.nd2",
  alignedPositions: [0, 1, 2],
  roiPositions: [0, 1],
  roiCount: 12,
  hasAnnotations: false,
  hasAnalysis: false,
};

export const sampleFrame: LoadedFrame = {
  width: 2,
  height: 2,
  contrastMin: 0,
  contrastMax: 65535,
  pixels: new Uint16Array([5, 10, 15, 20]),
};

/**
 * A fake for the slice's own behavior tests. It implements the same port the
 * native adapter does, so the tests that use it are unit tests, never
 * integration evidence for `@lisca/native`.
 */
export const fakeReaderLayer = (options?: {
  readonly report?: WorkspaceReport | undefined;
}): Layer.Layer<WorkspaceReader> => {
  const report = options?.report ?? sampleReport;
  return Layer.succeed(
    WorkspaceReader,
    WorkspaceReader.of({
      read: (workspacePath) =>
        workspacePath === sampleWorkspacePath
          ? Effect.succeed(report)
          : Effect.fail(
              new WorkspaceUnreadable({
                workspacePath,
                reason: `not_found: workspace ${workspacePath} does not exist`,
              }),
            ),
      loadFrame: (source) =>
        source.path === "/data/source.nd2"
          ? Effect.succeed(sampleFrame)
          : Effect.fail(
              new FrameUnreadable({
                sourcePath: source.path,
                reason: `not_found: source ${source.path} does not exist`,
              }),
            ),
    }),
  );
};

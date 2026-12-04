import { Context, type Effect } from "effect";

import type {
  FrameIndex,
  FrameUnreadable,
  LoadedFrame,
  NativeSource,
  NativeUnavailable,
  WorkspaceReport,
  WorkspaceUnreadable,
} from "./report";

/**
 * The slice's one seam to the LiSCA native core.
 *
 * The Effect page reads a workspace through this port, never through
 * `/app/*` or the Axum API and never by re-deriving domain answers in
 * TypeScript. Two Layers implement it: `layerNative` calls the built
 * `@lisca/native` addon in the Bun host, and `layerHttp` speaks the slice's
 * own browser-facing JSON transport.
 */
export class WorkspaceReader extends Context.Service<
  WorkspaceReader,
  {
    readonly read: (
      workspacePath: string,
    ) => Effect.Effect<WorkspaceReport, WorkspaceUnreadable | NativeUnavailable>;
    readonly loadFrame: (
      source: NativeSource,
      frame: FrameIndex,
    ) => Effect.Effect<LoadedFrame, FrameUnreadable | NativeUnavailable>;
  }
>()("fullstack/WorkspaceReader") {}

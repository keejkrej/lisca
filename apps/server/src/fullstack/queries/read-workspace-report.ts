import { Query } from "@effect/ui";
import { Effect, Schema } from "effect";

import { WorkspaceReader } from "../workspace/port";
import { NativeUnavailable, WorkspaceReportSchema, WorkspaceUnreadable } from "../workspace/report";

/**
 * The workspace report the page shows.
 *
 * The query's implementation is the `WorkspaceReader` port, so the same page
 * reads native data in the Bun host and the JSON transport in the browser.
 * SSR renders whatever the native core answers within the render budget.
 */
export class ReadWorkspaceReport extends Query.Service<ReadWorkspaceReport>()(
  "fullstack/ReadWorkspaceReport",
  {
    args: { workspacePath: Schema.String },
    success: WorkspaceReportSchema,
    error: Schema.Union([WorkspaceUnreadable, NativeUnavailable]),
    staleTime: "30 seconds",
  },
) {
  static readonly layer = this.toLayer(
    Effect.gen(function* () {
      const reader = yield* WorkspaceReader;
      return ({ workspacePath }: { readonly workspacePath: string }) => reader.read(workspacePath);
    }),
  );
}

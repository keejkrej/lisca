import { describe, expect, it } from "vite-plus/test";

import { alignCropRequestId, workspaceTag } from "../src/crop-request";

describe("crop request identity", () => {
  it("does not collide across workspaces for the same position and attempt", () => {
    const first = alignCropRequestId("/data/workspace-a", 0, "attempt-1");
    const second = alignCropRequestId("/data/workspace-b", 0, "attempt-1");
    expect(first).not.toBe(second);
    expect(first.startsWith("align-crop-")).toBe(true);
    expect(first).not.toContain("/data/workspace-a");
    expect(workspaceTag("/data/workspace-a")).not.toBe(workspaceTag("/data/workspace-b"));
  });

  it("produces a fresh id for a repeated attempt in the same workspace", () => {
    const first = alignCropRequestId("/data/workspace-a", 0, "attempt-1");
    const second = alignCropRequestId("/data/workspace-a", 0, "attempt-2");
    const generated = alignCropRequestId("/data/workspace-a", 0);
    expect(first).not.toBe(second);
    expect(generated).not.toBe(first);
  });
});

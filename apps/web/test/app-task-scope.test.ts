import { describe, expect, it } from "vite-plus/test";

import {
  APP_TASK_CENTER_OPEN_HOLD_MS,
  appTaskCenterOpenIsHeld,
} from "../src/components/app-task-center-open";
import {
  filterAppTasks,
  taskMatchesAppTaskScope,
  appTaskCenterCopy,
  appTaskScopeForPath,
} from "../src/components/app-task-scope";

const task = (kind: string) => ({ kind });

describe("app task scope", () => {
  it("lists crop tasks on Annotate and analysis tasks on Analysis", () => {
    expect(appTaskScopeForPath("/annotate")).toBe("crop");
    expect(appTaskScopeForPath("/analysis")).toBe("analysis");
    expect(appTaskScopeForPath("/align")).toBeNull();
    expect(appTaskScopeForPath("/metadata")).toBeNull();
    expect(appTaskScopeForPath("/assay")).toBeNull();

    const tasks = [
      task("crop-roi"),
      task("analysis/transfection"),
      task("analysis/killing"),
      task("analysis/custom"),
    ];

    expect(taskMatchesAppTaskScope("crop-roi", "crop")).toBe(true);
    expect(taskMatchesAppTaskScope("analysis/transfection", "crop")).toBe(false);
    expect(filterAppTasks(tasks, "crop").map((item) => item.kind)).toEqual(["crop-roi"]);
    expect(filterAppTasks(tasks, "analysis").map((item) => item.kind)).toEqual([
      "analysis/transfection",
      "analysis/killing",
      "analysis/custom",
    ]);
    expect(appTaskCenterCopy("crop")).toEqual({
      label: "Tasks",
      title: "Tasks",
      description: "Background crop computations",
      emptyTitle: "No crop tasks yet",
      emptyMessage: "Long-running crop computations will appear here.",
    });
    expect(appTaskCenterOpenIsHeld(1_000, 1_000 + APP_TASK_CENTER_OPEN_HOLD_MS - 1)).toBe(true);
    expect(appTaskCenterOpenIsHeld(1_000, 1_000 + APP_TASK_CENTER_OPEN_HOLD_MS)).toBe(false);
    expect(appTaskCenterOpenIsHeld(0, 1_000)).toBe(false);

    expect(appTaskCenterCopy("analysis")).toEqual({
      label: "Tasks",
      title: "Tasks",
      description: "Background analysis computations",
      emptyTitle: "No analysis tasks yet",
      emptyMessage: "Long-running analysis computations will appear here.",
    });
  });
});

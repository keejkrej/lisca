import type { AlignerSource, MemoryKind } from "@lisca/contracts";
import type { HostFilePickerMode } from "@lisca/utils";

import {
  forgetRecentAssay,
  forgetRecentSource,
  forgetRecentWorkspace,
  readRecentMemory,
  touchRecentMemory,
  type RecentMemoryTouch,
} from "../session/recent-memory";

export type AppWizardMemoryTouch = RecentMemoryTouch;

export function touchAppWizardMemory(touch: AppWizardMemoryTouch): void {
  touchRecentMemory("lisca", touch);
}

export function forgetAppAssay(path: string): void {
  forgetRecentAssay("lisca", path);
}

export function forgetAppWorkspace(path: string): void {
  forgetRecentWorkspace("lisca", path);
}

export function forgetAppSource(mode: HostFilePickerMode, path: string): void {
  forgetRecentSource("lisca", mode, path);
}

export function readAppWizardMemoryRecent(kind: MemoryKind): {
  workspaces: Array<{ path: string; label?: string | undefined }>;
  sources: Array<{ source: AlignerSource; label?: string | undefined }>;
  assays: Array<{
    path: string;
    assayLabel?: string | undefined;
    workspacePath?: string | undefined;
  }>;
} {
  const memory = readRecentMemory("lisca");

  if (kind === "workspace") {
    return {
      workspaces: memory.workspaces.map(({ path, label }) => ({ path, label })),
      sources: [],
      assays: [],
    };
  }
  if (kind === "source") {
    return {
      workspaces: [],
      sources: memory.sources.map(({ source, label }) => ({ source, label })),
      assays: [],
    };
  }
  return {
    workspaces: [],
    sources: [],
    assays: memory.assays.map(({ path, assayLabel, workspacePath }) => ({
      path,
      assayLabel,
      workspacePath,
    })),
  };
}

import type { AlignerSource } from "@lisca/contracts";
import type { AppAssayJson, AppDataSourceKind } from "@lisca/contracts/assay";

import { assayDisplayLabel } from "../app/app-assay-json";
import { toAppSource } from "../app/source";
import { touchAppWorkSessionFromAssayPath } from "./work-session";

export type RestoreAppWorkSessionArgs = {
  assayJsonPath: string;
  readAssayJson: (path: string) => Promise<AppAssayJson>;
  loadAssayJson: (assayJson: AppAssayJson) => void;
  setShellWorkspacePath: (path: string | null) => void;
  setAlignWorkspacePath: (path: string | null) => void;
  setAnnotateWorkspacePath: (path: string | null) => void;
  setAlignSource: (source: AlignerSource | null) => void;
  resumePendingRuns: (workspacePath: string) => Promise<void>;
};

export async function restoreAppWorkSession({
  assayJsonPath,
  readAssayJson,
  loadAssayJson,
  setShellWorkspacePath,
  setAlignWorkspacePath,
  setAnnotateWorkspacePath,
  setAlignSource,
  resumePendingRuns,
}: RestoreAppWorkSessionArgs): Promise<void> {
  const assayJson = await readAssayJson(assayJsonPath);
  loadAssayJson(assayJson);

  const workspacePath = assayJson.workspace.path.trim() || null;
  const dataSourceKind: AppDataSourceKind = assayJson.data.type;
  const folderTemplate =
    assayJson.data.type === "folder"
      ? {
          subfolder: assayJson.data.template.subfolder,
          filename: assayJson.data.template.filename,
        }
      : undefined;
  const source = toAppSource({
    kind: dataSourceKind,
    dataPath: assayJson.data.path,
    ...(folderTemplate !== undefined ? { folderTemplate } : {}),
  });

  setShellWorkspacePath(workspacePath);
  setAlignWorkspacePath(workspacePath);
  setAnnotateWorkspacePath(workspacePath);
  setAlignSource(source);

  touchAppWorkSessionFromAssayPath(assayJsonPath, assayDisplayLabel(assayJson));
  if (workspacePath) {
    await resumePendingRuns(workspacePath);
  }
}

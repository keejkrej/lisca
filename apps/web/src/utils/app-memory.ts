import type { AlignerSource } from "@lisca/contracts";
import type { AppAssayJson } from "@lisca/contracts/assay";
import { toAppSource } from "@lisca/client/app/source";
import { assayDisplayLabel } from "@lisca/client/app-assay-json";
import { touchAppWizardMemory } from "@lisca/client/app/wizard-memory";

export function recordAppWorkspaceMemory(path: string, label?: string): void {
  touchAppWizardMemory({
    kind: "workspace",
    path,
    ...(label !== undefined ? { label } : {}),
  });
}

export function recordAppSourceMemory(source: AlignerSource, label?: string): void {
  touchAppWizardMemory({
    kind: "source",
    source,
    ...(label !== undefined ? { label } : {}),
  });
}

/**
 * Remember an opened or saved assay, plus its workspace and source, so the
 * workspace and source pickers of a new assay offer them too.
 */
export function recordAppAssayMemory(assayJsonPath: string, assayJson: AppAssayJson): void {
  const label = assayDisplayLabel(assayJson);
  const workspacePath = assayJson.workspace.path.trim();
  touchAppWizardMemory({
    kind: "assay",
    path: assayJsonPath,
    assayLabel: label,
    ...(workspacePath ? { workspacePath } : {}),
  });
  if (workspacePath) recordAppWorkspaceMemory(workspacePath, label);
  const source = toAppSource({
    kind: assayJson.data.type,
    dataPath: assayJson.data.path,
    ...(assayJson.data.type === "folder"
      ? {
          folderTemplate: {
            subfolder: assayJson.data.template.subfolder,
            filename: assayJson.data.template.filename,
          },
        }
      : {}),
  });
  if (source) recordAppSourceMemory(source);
}

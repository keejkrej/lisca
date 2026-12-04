import { readAppWizardMemoryRecent } from "@lisca/client/app/wizard-memory";
import type { MemoryKind } from "@lisca/contracts";

const emptyRecent = { workspaces: [], sources: [], assays: [] };

export function useAppMemoryRecent(kind: MemoryKind, enabled: boolean) {
  if (!enabled) return emptyRecent;
  return readAppWizardMemoryRecent(kind);
}

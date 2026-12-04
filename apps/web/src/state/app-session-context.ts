import type { AppAssayJson } from "@lisca/contracts/assay";
import { Context } from "effect";

export type AppSessionContextValue = {
  /**
   * Load an assay.json into the wizard, point Align/Annotate at its workspace, and
   * reattach any crop or analysis run still going there.
   */
  readonly openAssay: (assayJsonPath: string) => Promise<AppAssayJson>;
  /** Root-level navigation callback owned by `AppWorkSessionGate` (survives page unmounts). */
  readonly navigate?: ((to: string) => void) | undefined;
};

export const AppSessionPort = Context.Reference<AppSessionContextValue | null>(
  "lisca/AppSessionPort",
  { defaultValue: () => null },
);

let activeAppSession: AppSessionContextValue | null = null;

export function setActiveAppSession(session: AppSessionContextValue | null): void {
  activeAppSession = session;
}

export function getActiveAppSession(): AppSessionContextValue {
  if (!activeAppSession) {
    throw new Error("App session is not active (AppWorkSessionGate not mounted)");
  }
  return activeAppSession;
}

export function navigateAppRoot(to: string): boolean {
  if (!activeAppSession?.navigate) return false;
  activeAppSession.navigate(to);
  return true;
}

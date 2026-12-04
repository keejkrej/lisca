import type { AlignerSource } from "@lisca/contracts";
import type { LiscaAppId } from "@lisca/utils";
import { liscaLocalStorage, readStorageJson, writeStorageJson } from "@lisca/utils";

export type { LiscaAppId };

export type WorkSession = {
  id: string;
  workspacePath?: string | undefined;
  assayJsonPath?: string | undefined;
  source?: AlignerSource | null | undefined;
  label?: string | undefined;
  lastOpenedAt: string;
  snapshot?: unknown;
};

const WORK_SESSIONS_CAP = 20;
const WORK_SESSIONS_KEY = "lisca.workSessions";

function generateId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

function pathLabel(path: string): string {
  const parts = path.split(/[/\\]/).filter(Boolean);
  return parts.at(-1) ?? path;
}

export function appAssayJsonPathForSaveTo(saveTo: string): string {
  const sep = saveTo.includes("\\") && !saveTo.includes("/") ? "\\" : "/";
  return `${saveTo.replace(/[/\\]+$/, "")}${sep}assay.json`;
}

export function isValidWorkSession(_appId: LiscaAppId, session: WorkSession): boolean {
  return Boolean(session.assayJsonPath?.trim() || session.workspacePath?.trim());
}

function sessionIdentity(session: WorkSession): string {
  if (session.assayJsonPath?.trim()) {
    return JSON.stringify({ assayJsonPath: session.assayJsonPath });
  }
  return JSON.stringify({
    workspacePath: session.workspacePath ?? null,
    source: session.source ?? null,
  });
}

export function readWorkSessions(_appId: LiscaAppId): WorkSession[] {
  const sessions = readStorageJson<WorkSession[]>(liscaLocalStorage(), WORK_SESSIONS_KEY) ?? [];
  return sessions.filter((session) => isValidWorkSession(_appId, session));
}

export function writeWorkSessions(_appId: LiscaAppId, sessions: WorkSession[]): void {
  writeStorageJson(liscaLocalStorage(), WORK_SESSIONS_KEY, sessions);
}

export function touchWorkSession(
  appId: LiscaAppId,
  entry: {
    workspacePath?: string;
    assayJsonPath?: string;
    source?: AlignerSource | null | undefined;
    label?: string | undefined;
    snapshot?: unknown;
  },
): WorkSession | null {
  const workspacePath = entry.workspacePath?.trim() || undefined;
  const assayJsonPath = entry.assayJsonPath?.trim() || undefined;
  if (!assayJsonPath && !workspacePath) return null;

  const now = new Date().toISOString();
  const draft: WorkSession = {
    id: generateId(),
    workspacePath,
    assayJsonPath,
    source: entry.source ?? null,
    label:
      entry.label ??
      (assayJsonPath
        ? pathLabel(assayJsonPath)
        : workspacePath
          ? pathLabel(workspacePath)
          : undefined),
    lastOpenedAt: now,
    snapshot: entry.snapshot,
  };
  const identity = sessionIdentity(draft);
  const sessions = readWorkSessions(appId).filter(
    (session) => sessionIdentity(session) !== identity,
  );
  const updated = [draft, ...sessions].slice(0, WORK_SESSIONS_CAP);
  writeWorkSessions(appId, updated);
  return draft;
}

export function touchAlignWorkSessionFromState(state: {
  workspacePath: string | null;
  source: AlignerSource | null;
}): void {
  if (!state.workspacePath?.trim() || !state.source) return;
  touchWorkSession("lisca", {
    workspacePath: state.workspacePath,
    source: state.source,
  });
}

export function touchAnnotateWorkSessionFromState(state: { workspacePath: string | null }): void {
  if (!state.workspacePath?.trim()) return;
  touchWorkSession("lisca", {
    workspacePath: state.workspacePath,
  });
}

export function touchAppWorkSessionFromAssayPath(assayJsonPath: string, label?: string): void {
  const trimmed = assayJsonPath.trim();
  if (!trimmed) return;
  touchWorkSession("lisca", {
    assayJsonPath: trimmed,
    label,
  });
}

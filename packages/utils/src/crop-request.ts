/**
 * Stable, secret-free tag for a workspace path.
 *
 * Request ids must distinguish workspaces without embedding the raw path in
 * display state or logs. A 32-bit FNV-1a hash is enough identity for an id; the
 * attempt nonce keeps every start unique.
 */
export function workspaceTag(workspacePath: string): string {
  let hash = 0x811c9dc5;
  for (let index = 0; index < workspacePath.length; index += 1) {
    hash ^= workspacePath.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, "0");
}

/** An attempt nonce that is unique across workspaces and repeated starts. */
export function newAttemptNonce(): string {
  if (typeof globalThis.crypto?.randomUUID === "function") {
    return globalThis.crypto.randomUUID();
  }
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
}

/**
 * Crop request id tied to the workspace and this attempt.
 *
 * Two workspaces cropping the same Position must never collide, and retrying
 * the same workspace must still produce a fresh id.
 */
export function alignCropRequestId(
  workspacePath: string,
  pos: number,
  nonce: string = newAttemptNonce(),
): string {
  return `align-crop-${workspaceTag(workspacePath)}-${pos}-${nonce}`;
}

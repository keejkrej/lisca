export let appAnnotateDirty = false;

export function setAppAnnotateDirty(dirty: boolean): void {
  appAnnotateDirty = dirty;
}

export function confirmAppAnnotateLeave(): boolean {
  if (!appAnnotateDirty) return true;
  return window.confirm("Discard unsaved annotation changes?");
}

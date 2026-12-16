import { keyboardShortcutsSubscription, type KeyboardShortcutBinding } from "@lisca/ui/shell";

/** Match the stage buttons on both Ctrl and Command keyboards. */
export function stageShortcuts<M>(
  actions: Readonly<Record<string, M | undefined>>,
  enabled = true,
) {
  const keys: KeyboardShortcutBinding<M>[] = [];
  for (const [key, message] of Object.entries(actions)) {
    if (message === undefined) continue;
    for (const modifiers of [{ ctrl: true }, { meta: true }]) {
      keys.push({ key, modifiers, message });
    }
  }
  return keyboardShortcutsSubscription(keys, { enabled });
}

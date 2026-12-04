import {
  resolveKeyboardShortcut,
  type KeyboardShortcut,
  type KeyboardShortcutContext,
} from "@lisca/utils";

import type { AppRouteTo } from "./use-app-navigate";

export const APP_PAGES: readonly { index: number; label: string; to: AppRouteTo }[] = [
  { index: 1, label: "Assay", to: "/assay" },
  { index: 2, label: "Metadata", to: "/metadata" },
  { index: 3, label: "Align", to: "/align" },
  { index: 4, label: "Annotate", to: "/annotate" },
  { index: 5, label: "Analysis", to: "/analysis" },
];

export type AppPageShortcutPlatform = "mac" | "other";

/** Mac uses Command. Windows and Linux use Control. */
export function appPageShortcutPlatform(
  platform = typeof navigator === "undefined" ? "" : navigator.platform,
): AppPageShortcutPlatform {
  return /Mac|iPhone|iPad|iPod/i.test(platform) ? "mac" : "other";
}

export function appPageShortcutBindings(
  platform: AppPageShortcutPlatform,
): readonly KeyboardShortcut[] {
  const modifiers = platform === "mac" ? { meta: true } : { ctrl: true };
  return APP_PAGES.map((page) => ({
    id: `app-page-${page.index}`,
    key: String(page.index),
    modifiers,
    allowInEditable: true,
    onTrigger() {},
  }));
}

export function appPageShortcutHint(index: number, platform: AppPageShortcutPlatform): string {
  return platform === "mac" ? `⌘${index}` : `Ctrl+${index}`;
}

export function appPageStepHint(
  direction: "up" | "down",
  platform: AppPageShortcutPlatform,
): string {
  const arrow = direction === "up" ? "↑" : "↓";
  return platform === "mac" ? `⌘${arrow}` : `Ctrl+${arrow}`;
}

function commandModifiers(platform: AppPageShortcutPlatform): { meta: true } | { ctrl: true } {
  return platform === "mac" ? { meta: true } : { ctrl: true };
}

/**
 * Previous or next rail page for Command/Control+Up/Down.
 * `null` means this is not that chord. `{ to: null }` means the chord matches
 * but the rail is already at that end.
 */
export function appPageStepTarget(
  context: KeyboardShortcutContext,
  platform: AppPageShortcutPlatform,
  current: AppRouteTo,
): { to: AppRouteTo | null } | null {
  const direction = context.key === "ArrowUp" ? -1 : context.key === "ArrowDown" ? 1 : 0;
  if (direction === 0) return null;
  const match = resolveKeyboardShortcut(
    [
      {
        id: "app-page-step",
        key: context.key,
        modifiers: commandModifiers(platform),
        allowInEditable: true,
        onTrigger() {},
      },
    ],
    context,
  );
  if (!match) return null;
  const index = APP_PAGES.findIndex((page) => page.to === current);
  if (index < 0) return { to: null };
  return { to: APP_PAGES[index + direction]?.to ?? null };
}

/** Command/Control+Left/Right, outside a text field. The webview uses this chord for history. */
export function appHorizontalHistoryArrow(
  context: KeyboardShortcutContext,
  platform: AppPageShortcutPlatform,
): boolean {
  if (context.key !== "ArrowLeft" && context.key !== "ArrowRight") return false;
  return (
    resolveKeyboardShortcut(
      [
        {
          id: "app-history-arrow",
          key: context.key,
          modifiers: commandModifiers(platform),
          allowInEditable: false,
          onTrigger() {},
        },
      ],
      context,
    ) != null
  );
}

/** Route for a page-number chord, or null when the event is not one. */
export function appPageForShortcut(
  context: KeyboardShortcutContext,
  platform: AppPageShortcutPlatform,
): AppRouteTo | null {
  const match = resolveKeyboardShortcut(appPageShortcutBindings(platform), context);
  if (!match) return null;
  return APP_PAGES.find((page) => String(page.index) === match.key)?.to ?? null;
}

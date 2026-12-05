# Design language

LiSCA should feel like a precise scientific instrument: quiet, legible, and direct. Every LiSCA stage shares one language. The full instrument contract is [`DESIGN.md`](../../DESIGN.md). Shell composition is [shell-ui.md](../ui/shell-ui.md). This page is the short entry for people and agents changing UI.

## Where values live

Edit `packages/design-tokens/src/opencode-palette.json` for GUI colors shared by Rune and the web app. Web token mappings live in `packages/design-tokens/src/tokens.ts`. Run `pnpm --filter @lisca/design-tokens generate` after an edit.

Primary actions use white text on OpenCode's neutral contrast surface, `#242424` in light mode and `#5C5C5C` in dark mode. Selected controls use `#F2F2F2` and `#2E2E2E`. Selected assay cards use `#EEEEEE` and `#3A3A3A` with a neutral check. OpenCode blue marks keyboard focus, links, and small progress indicators. Light focus uses `#3B5CF6` and dark focus uses `#A2BCFF`. GFP (`#10B981`) identifies biological signal. Success colors identify completed operations. Destructive colors mark errors and irreversible actions. The Studio icon and favicon have their own artwork.

Radius is 0. Outfit Variable is the only application family. Rails are `w-rail` (256px) with a `w-rail-content` column and `ml-rail-inset`. The top bar is `h-topbar` (56px).

## What to reuse

| Need                                                    | Import                                       |
| ------------------------------------------------------- | -------------------------------------------- |
| Button, field, dialog, select, slider                   | `@lisca/ui/button` or `@lisca/ui/primitives` |
| Class names                                             | `@lisca/ui/cn`                               |
| Rail, section, dialog surface, path field, state toggle | `@lisca/ui/patterns`                         |
| Stage frame, navbar, theme, workspace provider          | `@lisca/ui/shell`                            |
| Align, annotate, contrast, file picker, task center     | `@lisca/instrument`                          |

Render `<Button>`. Do not copy `buttonVariants` onto an app element.

Show and Edit use `StateToggleIndicator` and `aria-pressed`. Pressed toggles use a neutral surface with a high-contrast check. Save, Reset, and other momentary actions stay unselected.

Action order in a rail is Save, Back, Next, then Continue. Only Continue uses the primary fill.

## When a local control is allowed

A screen may compose primitives when no pattern exists yet. Promote the composition after a second product surface needs the same rule. Do not add product booleans to a shared pattern. Put the workflow in the app or in `@lisca/instrument`.

## Review

Check light and dark, a narrow viewport, and the empty, loading, and error states the change can reach. `packages/ui/test/theme-brand.test.ts` checks the accent and toggle color roles.

---
version: alpha
name: LiSCA Instrument
description: A precise, quiet instrument interface for scientific image workflows.
colors:
  primary: "#242424"
  primary-foreground: "#FFFFFF"
  selected: "#F2F2F2"
  background: "#FFFFFF"
  paper: "#FFFFFF"
  foreground: "#161616"
  ink: "#161616"
  muted: "#F2F2F2"
  stage: "#FAFAFA"
  muted-foreground: "#5C5C5C"
  border: "#0000001A"
  rule: "#0000001A"
  destructive: "#DC2626"
  gfp: "#10B981"
  brand: "#3B5CF6"
  brand-foreground: "#FFFFFF"
typography:
  display:
    fontFamily: Outfit Variable
    fontSize: 36px
    fontWeight: 700
    lineHeight: 40px
  page:
    fontFamily: Outfit Variable
    fontSize: 24px
    fontWeight: 600
    lineHeight: 32px
  pane:
    fontFamily: Outfit Variable
    fontSize: 18px
    fontWeight: 600
    lineHeight: 24px
  section:
    fontFamily: Outfit Variable
    fontSize: 14px
    fontWeight: 600
    lineHeight: 20px
  control:
    fontFamily: Outfit Variable
    fontSize: 12px
    fontWeight: 500
    lineHeight: 16px
  body:
    fontFamily: Outfit Variable
    fontSize: 13px
    fontWeight: 400
    lineHeight: 18px
  path:
    fontFamily: Outfit Variable
    fontSize: 12px
    fontWeight: 400
    lineHeight: 16px
  caption:
    fontFamily: Outfit Variable
    fontSize: 11px
    fontWeight: 500
    lineHeight: 16px
    letterSpacing: 0.12em
spacing:
  space-4: 4px
  space-8: 8px
  space-10: 10px
  space-12: 12px
  space-16: 16px
  space-24: 24px
  space-32: 32px
  space-48: 48px
rounded:
  sm: 0px
  md: 0px
  lg: 0px
  xl: 0px
  full: 0px
components:
  stage-shell:
    backgroundColor: "{colors.stage}"
    textColor: "{colors.foreground}"
    width: 1440px
    height: 900px
  stage-rail:
    backgroundColor: "{colors.stage}"
    textColor: "{colors.foreground}"
    width: 256px
  rail-content:
    width: 200px
  main-sheet:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    width: 928px
    rounded: "{rounded.xl}"
  top-bar:
    backgroundColor: "{colors.background}"
    textColor: "{colors.foreground}"
    height: 56px
  section-title:
    textColor: "{colors.foreground}"
    typography: "{typography.section}"
  primary-button:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.primary-foreground}"
    typography: "{typography.control}"
    rounded: "{rounded.full}"
    height: 36px
    padding: 12px
  outline-action:
    backgroundColor: "{colors.background}"
    textColor: "{colors.ink}"
    typography: "{typography.control}"
    rounded: "{rounded.full}"
    height: 32px
    padding: 12px
  muted-surface:
    backgroundColor: "{colors.muted}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.md}"
  muted-copy:
    backgroundColor: "{colors.background}"
    textColor: "{colors.muted-foreground}"
    typography: "{typography.body}"
  state-toggle-on:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.foreground}"
    typography: "{typography.control}"
    rounded: "{rounded.full}"
    height: 32px
  destructive-action:
    backgroundColor: "{colors.destructive}"
    textColor: "{colors.primary-foreground}"
    typography: "{typography.control}"
    rounded: "{rounded.full}"
    height: 36px
  gfp-indicator:
    backgroundColor: "{colors.gfp}"
    textColor: "{colors.ink}"
    size: 12px
    rounded: 999px
  control-border:
    backgroundColor: "{colors.border}"
    height: 1px
  section-rule:
    backgroundColor: "{colors.rule}"
    height: 1px
  navigation-step:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    size: 32px
    rounded: "{rounded.full}"
  navigation-caret:
    textColor: "{colors.ink}"
    size: 16px
  slider-thumb:
    backgroundColor: "{colors.paper}"
    size: 16px
    rounded: "{rounded.full}"
---

# LiSCA Design Language

## Overview

LiSCA should feel like a precise scientific instrument. High-contrast neutral surfaces keep image data primary. Blue accents mark keyboard focus, links, and small progress indicators. GFP green identifies biological signal. The stage shell and all instrument controls use Outfit Variable.

Every stage in LiSCA shares this language. Reuse the same shell, section, field, navigation, toggle, slider, and action primitives rather than introducing stage-local variants. The instrument `AppShell` is that language.

## Colors

- **Base, deep, and layer surfaces** use the shared [OpenCode palette](packages/design-tokens/src/opencode-palette.json). The stage surround is `#FAFAFA` in light mode and `#080808` in dark mode. Paper is `#FFFFFF` in light and `#161616` in dark. Raised dark surfaces use `#242424`.
- **Foreground** is `#161616` in light and `#FAFAFA` in dark. Muted text is `#5C5C5C` in light and `#AEAEAE` in dark.
- **Primary actions** use white text on `#242424` in light mode and `#5C5C5C` in dark mode.
- **Selected surfaces** use `#F2F2F2` in light mode and `#2E2E2E` in dark mode. Selected assay cards use `#EEEEEE` and `#3A3A3A` with a neutral check. Keyboard focus uses `#3B5CF6` in light mode and `#A2BCFF` in dark mode.
- **Borders and rules** use black at 10% opacity in light mode and white at 10% in dark mode.
- **Success** uses the palette's semantic green for completed operations.
- **Destructive (`#DC2626`):** irreversible or error states only. Do not tint it with the brand.
- **GFP (`#10B981`):** biological GFP signal and its legend only. Never LiSCA chrome.

## Typography

Outfit Variable is the only application family. Use the semantic tokens without local resizing: display for hero data, page for workspace titles, pane for sheet and dialog titles, section for collapsible rail headings, control for field labels and controls, body for explanatory and rail copy, path for compact paths and indices, and tracked caption for metadata.

Section hierarchy is mandatory: a rail section title is 14px/20px semibold, while its labels and controls are 12px/16px medium. A section title must never be equal to or smaller than its contents.

## Layout

The reference desktop stage is 1440px by 900px with 16px vertical stage visible. Its fixed columns are 256px / 928px / 256px. The center column begins with a 56px top bar and uses a 12px gap before the main sheet. Each rail centers a 200px content column horizontally. Vertically center a rail stack only while its complete contents fit; when it overflows, align it to block-start and let the rail own scrolling so the first control remains reachable. The scrolling viewport spans the full 256px rail so its scrollbar occupies the outer gutter and never overlays the 200px control column. Use 16px between independently collapsible sections and 8px between controls within a section.

Scrollable main documents use a full-sheet viewport with a separately centered content measure. The constrained form or result column never owns overflow, so its scrollbar stays at the outer edge of the 928px sheet instead of crossing fields or row actions. Use a nested local scroller only when the nested region is an independently navigable bounded widget, such as a file list or task queue.

Rail density follows task relationships, not a global one- or two-column rule. Full-width controls are required for tools, segmented controls, primary or destructive actions, user-authored text, long labels, and unrelated commands. Exactly two short product-authored controls may share a named action pair only when they have the same task scope and comparable visual weight. The sole state/action exception is Edit/Reset when Edit keeps its persistent state indicator. At the canonical 200px measure, a pair uses two 96px cells with an 8px gutter and stacks below 200px without changing DOM or focus order. Never truncate a product command to make a pair fit; user-authored labels always remain full width. Semantic coordinate and dimension fields use the stricter paired-field pattern: only X/Y or Width/Height members with the same noun, unit, validation, and lifecycle.

Rail sections follow task order, not implementation order. In Align, Geometry mirrors Tool: Offset X/Y for Pan, Rotation for Rotate, Spacing X/Y for Zoom spacing, then Pattern Width/Height for Zoom pattern. Magnifier is view-only and therefore has no Geometry field.

At narrower widths, preserve the center workspace and move rails into body-owned overlays. Do not duplicate or remount stateful rail content when an overlay opens.

## Elevation & Depth

Use tonal layering plus a 1px hairline on the sheet. Muted stage rails stay flat; the white top bar and main sheet use `border border-border` with no drop shadow. Dialogs may use a scrim, but their surface stays flat and square. Avoid ad hoc shadows and floating-card stacks.

## Shapes

Every instrument surface is square: radius is 0px on sheets, dialogs, cards, inputs, buttons, toggles, chips, navigation steps, and slider thumbs. Radio dots, switch thumbs, avatars, and tiny status LEDs stay circular. Do not mix rounded and square corners in one control family.

## Components

Use LiSCA-owned controls through `@lisca/ui/primitives` or a focused path such as `@lisca/ui/button`. Maintain these controls directly, using native HTML semantics and `@effect/ui-kit` for interaction behavior. Product code must not deep-import implementation files or duplicate an existing control. Keep product workflows in `@lisca/instrument` and shared presentation in `@lisca/ui/patterns` or `@lisca/ui/shell`. Validate control changes visually and with keyboard, focus, and pointer interaction checks.

State controls and actions must be distinguishable before interaction. **Show** and **Edit** always render a persistent state indicator and set `aria-pressed`. Pressed toggles use a neutral surface and a high-contrast check. Save, Reset, Auto, Undo, and exclusion commands are momentary actions.

Grid **Show / Reset** is a named two-column action pair: both labels are short, they share one grid-visibility task scope, and Show retains its persistent state indicator. This is the canonical toggle/reset exception to the full-width rule.

Contrast **Lock / Auto** is the same named two-column pair, lock left and Auto right: both labels are short and they share one window scope, so Lock sits beside Auto rather than on its own row. Lock uses the persistent indicator and `aria-pressed`. Its pressed state uses the neutral selected surface with a high-contrast check. Auto is the momentary action that refits the current window.

Expert mode is a workspace-level setting. Show its compact checkmark toggle in the LiSCA top bar on routes that provide an expert view. It uses the same persistent indicator and neutral pressed surface as Show and Edit. It sits immediately after Tasks in the left cluster; the right cluster contains only Connected and theme. Never place Expert at the bottom of a scrolling rail.

Read-only source and workspace paths are full-width picker triggers, not editable inputs. The complete surface opens the picker and always exposes the same trailing **Browse** action so identical behavior has an identical affordance.

Control height follows placement, not visual variant. Rail buttons and toggles are 32px whether solid, outline, or destructive. Main-form and dialog actions are 36px. Use a larger size only when a named component recipe explicitly requires it.

Tool rows are full-width and ordered by the operation they affect. Align uses Pan, Rotate, Zoom spacing, Zoom pattern, then Magnifier. Annotate appends Magnifier after its edit tools. Magnifier is always the bottom tool, operates on the view only, and never mutates a grid, mask, annotation, or saved output. Independent locks sit with Zoom spacing and Zoom pattern.

Previous/next controls use the same regular caret family as section-collapse controls, rendered at 16px in dark ink and optically centered inside 32px square buttons. Do not use text glyph arrows. Every slider renders a visible 16px square thumb, including endpoint values.

Stage mapping:

- **Assay / Metadata / Analysis:** left rail owns workflow navigation, center owns the active task or result document, and right rail owns basic/expert controls.
- **Align:** left rail contains Navigation, Contrast, and Tool; right rail contains Grid, Geometry, Selection, and Action.
- **Annotate:** left rail contains Navigation, Contrast, and segmentation Tool; right rail contains Mode, Labels, Edit, optional Brush, and Action.

Every stage uses the same shell, control set, names, and order.

Action is the final rail section. Output-path and included/excluded count labels stay out of the compact rail unless they are required to make the next action safe.

## Do's and Don'ts

- Do keep section titles visibly above control text in the hierarchy.
- Do use full-width stacks for tool rows, primary actions, destructive actions, long labels, and unrelated controls.
- Do use a named action pair for exactly two short product-authored commands with one task scope.
- Do preserve the 200px rail measure and 8px paired-field gutter across every stage.
- Do expose toggle state persistently and give every icon-only control an accessible name.
- Do check `@lisca/ui/primitives` before adding a product-local primitive.
- Do keep image navigation, overlays, and hit testing on the same viewport transform.
- Do use the LiSCA accent for keyboard focus, links, and small progress indicators.
- Don't use fallback or mixed font families inside the application interface.
- Don't duplicate or deep-import an existing shared control; extend its owned implementation in `@lisca/ui`.
- Don't pair controls with unrelated scope, mismatched emphasis, user-authored text, or labels that cannot scan comfortably in 96px.
- Don't style a momentary action as selected, or a toggle as an ordinary outline action.
- Don't use ad hoc shadows, text-glyph arrows, invisible slider thumbs, or stage-specific control geometry.
- Don't use GFP green as a generic success, primary-action, or LiSCA chrome color.
- Don't use destructive red as the brand.
- Don't tint rails or flood backgrounds with the brand color.

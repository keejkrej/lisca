# Shell UI

Owned layout and theme for the LiSCA web shell (`@lisca/ui`).

The repository-wide visual contract is [`DESIGN.md`](../../DESIGN.md). This document describes
how the shell modules implement that contract; it does not define app-specific alternatives.

## Theme

The OpenCode colors shared by the web and native shells live in `packages/design-tokens/src/opencode-palette.json`. `packages/design-tokens/src/tokens.ts` maps them to web tokens. Run `pnpm --filter @lisca/design-tokens generate` after edits. `packages/ui/theme.css` imports the generated variables and defines the component classes.

LiSCA sets `data-lisca-app` on the document root. Primary actions use the neutral contrast surface. Neutral fills and checks mark selection. `--ring` follows the active scheme's keyboard focus color, and `--instrument-gfp` marks GFP signal.

Do not scatter layout tint tokens (`railChrome`, `panel`, `stat`, etc.); shell surfaces use `background` + `border`.

## Instrument stage shell

Every LiSCA stage uses one `AppShell`: muted stage surround, 16px gutters, floating paper main sheet, 256px rails, and a 56px `AppShell.TopBar`. There is no classic Header variant. The reference desktop is 1440×900 with fixed columns **256px / 928px / 256px** (`w-rail` rails, `h-topbar` top bar). The top bar and paper sheet are flat (`rounded-none border border-border`); rails stay flat. Frames come from `@lisca/ui/shell`. Rails, sections, and dialogs come from `@lisca/ui/patterns`.

```tsx
<AppShell>
  <AppShell.Body>
    <AppShell.Left>
      <RailSidebar>{/* nav + instrument */}</RailSidebar>
    </AppShell.Left>
    <AppShell.MainColumn>
      <AppShell.TopBar>{/* ShellNavbar */}</AppShell.TopBar>
      <AppShell.Main>
        <ViewportCard>
          <StageCanvas aspect="wide" captionLeft="…" captionRight="…">
            {/* canvas */}
          </StageCanvas>
        </ViewportCard>
      </AppShell.Main>
    </AppShell.MainColumn>
    <AppShell.Right>
      <RailSidebar>{/* instruction + instrument / action */}</RailSidebar>
    </AppShell.Right>
  </AppShell.Body>
</AppShell>
```

Do **not** put instrument tools or save actions in `AppShell.Dock` / `DockStrip`. Bottom docks are not the live instrument chrome.

### Rails and StageCanvas

| Piece                                                   | Role                                                                                            |
| ------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `RailSidebar`                                           | Full 256px overflow viewport; centers a fixed 200px `RailSectionStack` with 16px section rhythm |
| `PanelSection appearance="rail"`                        | Collapsible rail section (vertical carets)                                                      |
| `RailControlStack` / `RailActionPair` / `RailFieldPair` | Body layout inside rail sections                                                                |
| `ViewportCard`                                          | Padded main sheet around the canvas                                                             |
| `StageCanvas`                                           | Shared muted well + tracked captions (`aspect="wide"` for Align, `square` for Annotate)         |

Stage shells keep both 256px rails inline at 1024px and wider. Below 1024px—or in portrait orientation—the same mounted rail content moves into body-owned overlays so the scientific workspace retains at least 512px.

### Stage rail mapping

- **Assay / Metadata / Analysis:** left — workflow navigation; center — active task or result document; right — basic/expert instrument stacks.
- **Align:** left — Navigation, Contrast, Tool; right — Grid, Geometry, Selection, Action.
- **Annotate:** left — Navigation, Contrast, segmentation Tool; right — Mode, Labels, Edit, optional Brush, Action.

Every stage reuses the same component rules, names, and order.

### LiSCA help and Expert

LiSCA’s top-bar information button opens the page's quick guide. The right rail contains controls rather than a duplicate Instruction section. Expert mode is a workspace-level setting. Use the same persistent indicator and neutral pressed surface as Show and Edit. Place the toggle immediately after Tasks in the left cluster on routes with an expert body; the right cluster contains the server alert (only when unreachable), information button, settings, and theme. Never put Expert at the bottom of a scrolling rail.

The LiSCA Align basic rail shows Navigation (Channel and Frame), Contrast, Grid, Tool, Selection, and
Action. Expert adds Position, Z, Geometry, and Drift. The Annotate basic rail shows Navigation
(Channel and Frame) and Contrast with the annotation controls. Expert adds Position, ROI, and Z.

### Action vocabulary

Action is the last rail section and the rail’s key controls, so every step uses the same names in the
same order:

| Name       | Meaning                                                                         |
| ---------- | ------------------------------------------------------------------------------- |
| `Save`     | Persist the current item (position, ROI). Never navigates.                      |
| `Back`     | Previous item in this step (or sub-step on Info); disabled on the first item.   |
| `Next`     | Next item in this step. Never saves; unsaved edits prompt Save/Discard/Cancel.  |
| `Continue` | Primary, always last: advance the workflow (next pending item, then next step). |

Order: `Save` → `Back` → `Next` → step-specific extras (`Open existing`, `Shuffle`) → `Continue`. Only
`Continue` uses the primary fill. Name exports by artifact (`Save PDF`). Avoid synonyms such as
“Jump”, “Next ROI”, or “Continue to analysis”.

`Back` never leaves the step; only `Continue` crosses into the next step. Returning to an earlier step
is the left step navigation's job.

| Step     | Action                                       |
| -------- | -------------------------------------------- |
| Assay    | Open existing, Continue                      |
| Info     | Back, Continue                               |
| Align    | Save, Back, Next, Continue                   |
| Annotate | Save, Back, Next, Shuffle (Expert), Continue |
| Results  | Save PDF                                     |

## Shell components (web)

Compose apps from shell primitives, not exported class strings:

| Component                      | Role                                                                                                                                                                              |
| ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `AppShell`                     | Root layout: muted surround, 16px gutters, floating paper sheet, rails, `TopBar`                                                                                                  |
| `AppShell.TopBar`              | Floating 56px header inside `MainColumn`                                                                                                                                          |
| `AppShell.MainScroll`          | Full-sheet document scroll viewport with a separately centered, non-scrolling content measure                                                                                     |
| `StageCanvas`                  | Shared stage well + caption row for Align/Annotate viewports                                                                                                                      |
| `Panel`                        | Bordered in-app frame (nav rail, sidebar cards)                                                                                                                                   |
| `ViewportCard`                 | Padded main-sheet frame around the canvas                                                                                                                                         |
| `Section`                      | Collapsible in-app section inside a `Panel` (rare direct use). Title is an accordion-style trigger (hover underline); `chevron="vertical"` (up/down) or `horizontal` (left/right) |
| `PanelSection`                 | Sidebar/rail placement variant of `Section`; full width, height hugs content; vertical carets                                                                                     |
| `RailControlStack`             | Default full-width vertical composition for independent controls in a stage rail                                                                                                  |
| `RailActionPair`               | Named, adaptive two-column composition for exactly two short product-authored actions with one task scope                                                                         |
| `RailFieldPair`                | Auto-stacking two-column composition reserved for semantic X/Y or Width/Height peers                                                                                              |
| `RailSectionStack`             | Canonical 16px vertical rhythm between independently collapsible stage-rail sections                                                                                              |
| `RailSidebar`                  | Full-width stage-rail scroller with a centered fixed 200px section measure and symmetric scrollbar gutters                                                                        |
| `SidebarStack`                 | Full-height scrolling sidebar region container (classic non-stage sidebars)                                                                                                       |
| `DockStrip`                    | Classic horizontal dock band — not used by the live Align or Annotate instrument stages                                                                                           |
| `DockSection`                  | Dock placement variant of `Section`; horizontal carets; `fit="hug"` (default) or `fit="panel"` for instruction copy                                                               |
| `DialogSurface` / `ModalScrim` | Modal chrome                                                                                                                                                                      |
| `useKeyboardShortcuts`         | Web keyboard bindings; pair with `dockToolShortcuts()` from `@lisca/ui-headless/dock` for digit tool keys                                                                         |

Placement styling lives inside `DockSection`, `PanelSection`, `RailSidebar`, and `SidebarStack` — not
exported as class strings.

Frame styling lives inside `panel.tsx` (`panelFrameClass`); not exported from the package.

## Composition model

**Stage rails** (live instrument chrome):

1. **Region container** — `RailSidebar`
2. **Section variant** — `PanelSection appearance="rail"`
3. **Body layout** — `RailControlStack` / `RailActionPair` / `RailFieldPair`

**Classic sidebars and docks** (document/wizard leftovers or non-instrument panels):

1. **Region container** — `SidebarStack` or `DockStrip`
2. **Section variant** — `PanelSection` or `DockSection`
3. **Body layout** — inline `flex` / `grid`

Stage-owned instrument composition lives in the stage rails (Align left and right, Annotate left and right, and the workflow nav plus right instrument stacks for Assay, Metadata, and Analysis). Do not revive bottom `*-dock` wrappers as product chrome.

### DockSection fit

- `fit="hug"` (default) — tool, action, save sections shrink to content width.
- `fit="panel"` — instruction sections use a stable band (`min-w-56 max-w-xs`).

```tsx
<DockSection fit="panel" title="Instruction">
  <p className="line-clamp-4 text-center text-sm leading-snug">{instruction}</p>
</DockSection>
<DockSection title="Action">…</DockSection>
```

Use LiSCA’s information button for stage guidance; use `fit="panel"` only when composing a classic horizontal dock.

### PanelSection

Rail and right-sidebar sections use `PanelSection`: full width (`w-full`), height hugs content. Inverse of `DockSection`, which stretches height in the dock row and uses variable width (`w-max`).

```tsx
<PanelSection appearance="rail" title="Action">
  <Button class="w-full" onClick={save}>
    Save
  </Button>
</PanelSection>
```

## Layout recipes (section bodies)

Stage rails use a centered 200px content measure. `PanelSection appearance="rail"` adds no outer
padding, so headers and bodies share that full measure. `RailSidebar` owns the full-width scroll
viewport and its inner `RailSectionStack` provides the exact 16px between sections. Compose each body
with the rail primitives:

```tsx
// Default: independent actions and controls stack full width.
<RailControlStack>
  <Button className="w-full">Shuffle</Button>
  <Button className="w-full">Continue</Button>
</RailControlStack>

// Exactly two short actions with the same task scope may share 96px cells.
<RailActionPair label="Grid visibility">
  <Toggle aria-pressed={shown}>Show</Toggle>
  <Button>Reset</Button>
</RailActionPair>

// Exception: semantic coordinate or dimension peers.
<RailFieldPair>
  <Field>Offset X…</Field>
  <Field>Offset Y…</Field>
</RailFieldPair>
```

At 200px, both pair primitives produce two 96px cells separated by an 8px gutter and automatically
stack when less space is available. `RailFieldPair` remains exclusive to X/Y and Width/Height peers
with matching noun, unit, validation, and lifecycle. `RailActionPair` accepts exactly two short,
product-authored controls with a shared task scope, such as Undo/Redo or Exclude all/Edge exclude;
its required label names that scope for assistive technology and makes the relationship explicit in
code. A toggle may pair with its Reset action only when it retains a persistent state indicator.
Primary, destructive, user-authored, long-label, unrelated, and tool-row controls stay full width in
`RailControlStack`; segmented controls remain one full-width composite.

Wrap stage sections in `RailSidebar`. It owns the full 256px overflow viewport and supplies a centered,
fixed 200px `RailSectionStack`; its 16px section rhythm is distinct from spacing inside a section.
The stack uses auto block margins, which center it while it fits and collapse when it overflows so
scrolling begins at the first section rather than at an unreachable negative offset. Symmetric stable
scrollbar gutters keep the 200px measure physically centered on platforms with non-overlay scrollbars,
so action pairs do not unexpectedly stack.

## Main document scrolling

`AppShell.Main` stays clipped in the stage shell so portrait panel controls remain fixed. Put forms,
sample lists, and result documents in its direct `AppShell.MainScroll` child. The module keeps the
scroll viewport at the full main-sheet edge and gives callers a centered `contentClass` measure:

```tsx
<AppShell.Main>
  <AppShell.MainScroll contentClass="max-w-[52rem] px-12 py-10">
    <FormOrDocument />
  </AppShell.MainScroll>
</AppShell.Main>
```

Do not put `overflow-y-auto` on the constrained content column. A nested scroll owner is reserved
for an independently navigable bounded widget such as a file list, task queue, or select menu—not a
form section, sample collection, or result gallery.

The LiSCA top bar groups workspace controls by function. Its left cluster contains Tasks followed
immediately by the optional Expert checkmark toggle (Show/Edit family); its right cluster contains
only the theme toggle, plus a server alert when the server is unreachable. Expert is rendered only on
routes with an expert body and never belongs in a scrolling rail.

Server status is exception-only. The Rune desktop calls the native core in process and never shows
it. The Bun fullstack host serves the product and its own transport; Docker's nginx listener forwards
only to that loopback host. After about 2 s of failures a “Server unreachable” chip appears. Its
popover explains that nothing is lost, gives the dev or deployment recovery hint, and offers Retry
now, while the app keeps retrying and hides the chip as soon as the host answers. Never show a
healthy “Connected” state.

Classic sidebars and horizontal docks keep their established layouts when still needed outside the
instrument stage:

```tsx
// Vertical action list (app wizard) — DockSection fit="hug" (default); no centering hacks
<div className="flex flex-col gap-2">
  <Button className="w-full justify-center" size="sm" variant="outline">…</Button>
</div>

// 2×2 tool/save matrix
<div className="flex w-full flex-col gap-2">
  <div className="grid w-full grid-cols-2 gap-2">…</div>
</div>

// 3-column save row
<div className="grid w-full grid-cols-3 gap-2">…</div>

// Wide cell
<div className="col-span-2 min-w-0">…</div>
```

## Rules

1. **One layout background:** muted surround + paper sheet. There is no classic full-bleed `AppShell`.
2. **Structure = border, not tint:** panels and sections use `rounded-none border border-border bg-background`.
3. **Apps use shell components** — do not import layout class strings; `DockSection` / `PanelSection` / `RailSidebar` own their placement styles.
4. **Instrument chrome is stage rails** — 256px `RailSidebar`, `StageCanvas`, top-bar Expert; not bottom docks.
5. **Read-only path chips** may use `bg-muted/20` (`ReadonlyPathField`) as the one subtle inset.

## Out of scope

Maintain controls directly in `packages/ui/src/components/ui/`, composing `@effect/ui-kit` behaviors where interaction needs them. Keep public imports stable where practical. Remove unused controls and dependencies instead of retaining a full upstream catalog. Shell, patterns, and `@lisca/instrument` consume these shared controls.

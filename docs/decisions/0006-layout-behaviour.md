# 0006: Layout behaviour

Status: superseded by [0024](0024-split-tree.md) (2026-12-25)

**Context.** [ADR 0003](0003-pure-layout-module.md) makes `layout` pure, but leaves
open how focus, widths and the viewport behave.

**Decision.** For one workspace of single-pane columns:

- Columns are addressed by a `PaneId` that the caller allocates.
- A new column opens right of the focused one and takes focus.
- Closing the focused column focuses its left neighbour, or else the new first
  column, so closing a just-opened pane returns to its opener.
- Closing another column keeps the focused one at the same screen position where
  possible.
- Focus stops at the ends of the strip, without wrapping.
- Columns have a 1-cell separator between them and no outer border.
- A width is stored as what was asked for and resolved against the view, so presets
  adapt when the host terminal resizes.
- Presets count the separator, `floor((view + 1) * p) - 1`, so 1/3 + 2/3 and
  1/2 + 1/2 fit on one screen.
- Fixed widths are clamped to `1..=view` when resolved; the stored value is kept.
- Cycling a fixed width picks the first wider preset, or 1/3 if none is wider.
- Adjusting a width stores a fixed one, unless the size cannot change.
- The viewport scrolls the minimum needed to show the whole focused column, and
  never past the ends of the strip.
- Positions are relative to the viewport and unclipped (`x` may be negative).

**Consequences.** Render does the clipping. The core can size the PTYs of off-screen
columns. Stacked panes will change the column type and add `y` to a placement, so
callers should not assume one pane per column.

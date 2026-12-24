Status: done 2026-12-24

# Pure layout module

**Goal:** one workspace of single-pane columns: open, close, focus, resize, and a viewport that follows focus.
**ADRs:** `docs/decisions/0003-pure-layout-module.md`, `docs/decisions/0005-runtime-architecture.md`

## Decisions
- Columns are addressed by `PaneId`, which the core allocates. Stacks and multiple workspaces wait for milestone 3.
- Widths are stored as intent (`Width`) and resolved against the view, so presets adapt when the host terminal resizes.
- Presets count the separator: `floor((view + 1) * p) - 1`, so 1/3 + 2/3 and 1/2 + 1/2 fit on one screen.
- The viewport scrolls the minimum needed to show the whole focused column, and never past the ends of the strip.
- Layout returns unclipped positions relative to the viewport (`x` may be negative); render does the clipping.

## Assumptions
- ⚠ A new column opens right of the focused one and takes focus.
- ⚠ Closing the focused column focuses its left neighbour, or the new first column. Closing a just-opened pane returns to its opener.
- ⚠ There is a 1-cell separator between columns, with no outer border.
- Focus stops at the ends of the strip, without wrapping.
- Fixed widths are clamped to `1..=view` when resolved; the stored value is kept.
- Closing an unfocused column keeps the focused one at the same screen position where possible.

## Touches
- `src/layout.rs` (new), `src/layout/width.rs` (new), `src/lib.rs` (modify)
- `docs/decisions/0006-layout-behaviour.md` (new), `docs/architecture.md` (modify)

## Risks
- `cargo test <filter>` passes when nothing matches, so check that each `done` run reports at least one test.
- Stacked panes will change `Column` and add `y` to `Placement`; callers should not assume one pane per column.

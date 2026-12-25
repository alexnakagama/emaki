Status: done 2026-12-25
# Split tree layout
**Goal:** Replace the scrolling strip of columns with a binary split tree per workspace, where every
pane is on screen. The strip, its width presets and its slide are removed, not kept as an option.
**ADR:** to write, `docs/decisions/0024-split-tree.md`; supersedes 0006, 0012 and 0016.
## Decisions
- Opening splits the focused pane in half: to the right if `cols > 2 * rows`, else below. Cells are about twice as tall as wide.
- Each split stores its first side as a fraction (`cells`, `of`), so resizing the terminal and back restores sizes exactly.
- Each workspace keeps its panes in order of last focus. Closing the focused pane focuses the most recent one left, and moving left/right/up/down picks the most recent of the panes touching that edge. One mechanism, and going back returns where you were.
- Grow and shrink act on the nearest enclosing split of that axis, so the focused pane grows whichever side it is on.
- Moving to another workspace takes the focused pane alone, which splits the focused pane there.
- New hard rule: opening a pane resizes only the pane it splits, closing one only the sibling side of its split, and focusing none.
- Keys: `c` open (automatic side), `v` below (unchanged), `s` right (new), `-`/`=` width (unchanged), `_`/`+` height (new), `{`/`}` move pane, `r` unbound.
- Config: `column-width` and `animation` go, as do the commands `cycle-width` and `move-column-*`. A file using them is rejected, like any unknown name.
## Assumptions
- The status bar names every pane of the workspace, in tree order.
- An open or move that would leave a pane under 2 columns or 1 row does nothing.
- ⚠ Out of scope: zooming a pane, rotating a split, equalizing, dragging borders with the mouse, joined border corners. Zoom matters most, since panes now get small.
## Touches
- New: `src/layout/tree.rs`. Removed: `src/layout/width.rs`, `src/server/render/slide.rs`.
- Modified: `src/layout.rs`, `src/layout/workspaces.rs`, `src/config.rs`, `src/server/core.rs`, `src/server/core/{bindings,keys}.rs`, `src/server/runtime.rs`, `src/server/render.rs`, `src/server/render/{painter,worker,compose,bar}.rs`, `tests/session.rs`
## Risks
- Opening now resizes a running program, which it never did before: `State::open` sends no `Resize` today and must.
- A terminal shrunk below what the tree needs: sizes stay at 1 or more and overflow right or down, clipped by `compose`, without overlapping.
- `effects_match_the_workspace_over_every_short_sequence` (`src/server/core.rs:1553`) is the main safety net; keep it at depth 5.

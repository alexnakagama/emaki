Status: done 2026-12-26
# Drag separators to resize
**Goal:** Dragging the line between two panes with the left button moves it, live, under the pointer.
**ADR:** [0040](../../decisions/0040-drag-resize.md); amends [0019](../../decisions/0019-mouse.md) and [0024](../../decisions/0024-split-tree.md), which both excluded it.
## Decisions
- A split is named by one pane from each of its sides (`Border`) — their lowest common split is unique, and unlike an index in `lines()` it survives other panes opening or closing mid-drag.
- `Tree::drag` takes the pointer's cell, not a delta — the line stops at a minimum size and is picked up again when the pointer returns to it.
- `resize_in` and `drag` share one clamping helper on `Split` — the limits are written once.
- The press is tested against the live layout, as `pane_at` is, not the last scene — `Line` does not name its split, and `Scene` stays unchanged.
- `Workspace::border_at` finds nothing outside the view — in a view too small for the tree, a line can reach into the bar's row.
- The drag resizes panes on every motion event, through `State::resize` — same path as the keys.
- A press on a line changes no focus and does not leave scroll mode.
- `drop_lost_grab` ends the drag once either named pane is off screen: closed, moved, zoomed over, or another workspace.
## Assumptions
- Left button only; no double-click to equalize, no new setting (`mouse = false` turns it off).
- No highlight on the held line, and no change of pointer shape.
- A junction cell belongs to the line drawn through it, so it drags one line, never two.
- Nested splits keep their shares when an outer line moves, as with the resize keys.
- ⚠ One PTY resize per cell of movement is acceptable; it is not throttled.
## Touches
- `src/layout/tree.rs`, `src/layout.rs`, `src/server/core.rs` (modify)
- `docs/decisions/0040-drag-resize.md` (new); ADRs 0019 and 0024, `docs/architecture.md` (modify)
## Risks
- Programs that repaint slowly may flicker during a fast drag. Check by hand with `vim` and `htop`.
  - Checked with `nvim --clean` (no `vim` or `htop` installed): it was repainted correctly after a fast drag. Flicker was not judged: SGR reports were injected through tmux and only settled screens were captured.
- Shells may redraw their prompt on each resize and leave copies in the history. If so, consider resizing on release and record it in the ADR.
  - zsh with the author's prompt left no copies. bash with a prompt that wraps can overwrite output lines above it, or repeat a prompt line; single-jump resizes did this too, and cell-by-cell drags were no worse in the round trip compared. Resizing stays live.

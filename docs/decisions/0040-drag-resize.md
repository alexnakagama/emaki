# 0040: Drag separators to resize

Status: accepted (2026-12-26); amends [0019](0019-mouse.md) and [0024](0024-split-tree.md),
which left it out

**Context.** Panes could only be resized by key, `resize-step` cells at a time. The lines
between them ignored the mouse.

**Decision.**

- Dragging the line between two panes with the left button moves it, live, under the pointer.
- A split is named by one pane from each of its sides (`Border`). Their lowest common split
  is unique, and unlike an index in `lines()` the name survives other panes opening or
  closing mid-drag.
- `Tree::drag` takes the pointer's cell, not a delta. The line stops where a side reaches its
  minimum size and is picked up again when the pointer returns to it. The resize keys share
  that clamp, so the limits are written once.
- The press is tested against the live layout, as a press on a pane is, not the last scene:
  `Line` does not name its split, and `Scene` stays unchanged.
- There is no line to drag outside the view: in a view too small for the tree, a line can
  reach into the bar's row.
- The panes are resized on every motion event, the same way as by key, without throttling.
- A press on a line changes no focus and does not leave scroll mode.
- The drag ends once either named pane is off screen: closed, moved, zoomed over, or in
  another workspace.
- Only the left button drags, and there is no new setting: `mouse = false` turns this off
  with the rest of the mouse.

**Consequences.**

- The held line is not highlighted and the pointer does not change shape.
- A junction cell belongs to the line drawn through it, so it drags one line, never two.
- Nested splits keep their shares when an outer line moves, as with the keys.
- Closing a named pane ends the drag even if the line is still there.
- There is no double-click to equalize.
- A program may get one PTY resize per cell of movement.

**Checked by hand**, with mouse reports injected through tmux.

- `nvim --clean` was repainted correctly after a fast drag. `vim` and `htop` were not
  installed, and flicker was not judged, as only settled screens were captured.
- zsh with the author's prompt left no copies of it in the history.
- bash with a prompt that wraps can overwrite output lines above it, or repeat a prompt
  line. Single-jump resizes did this too, and cell-by-cell drags were no worse in the round
  trip compared, so resizing stays live rather than waiting for the release.

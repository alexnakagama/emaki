# 0024: Split tree layout

Status: accepted (2026-12-25); amended by [0028](0028-pane-zoom.md),
[0040](0040-drag-resize.md) and [0042](0042-last-swap-equalize.md)

**Context.** A workspace was a strip of columns wider than the view, which scrolled to the
focused one ([0006](0006-layout-behaviour.md), [0012](0012-stacked-panes.md)) and slid there
([0016](0016-animation.md)). Every pane of a workspace should be on screen instead.

**Decision.** A workspace is a binary split tree. The strip, its width presets and its slide
are removed, not kept as an option.

- A split puts two subtrees side by side or one above the other, with a 1-cell line between
  them. A pane is split down to no less than 2 columns by 1 row.
- `c` halves the focused pane: to the right if `cols > 2 * rows`, else below, cells being
  about twice as tall as wide. `s` splits it to the right and `v` below.
- Each split stores its first side as a fraction (`cells` of `of`), so resizing the terminal
  and back restores the sizes exactly.
- Each workspace keeps its panes in order of last focus. Closing the focused pane focuses the
  most recent one left, and moving the focus picks the most recent of the panes touching
  that edge. Going back therefore returns where you were.
- Closing a pane gives its room to the other side of its split.
- `-` and `=` change the width and `_` and `+` the height. Each moves the nearest enclosing
  line of that axis, so the focused pane grows whichever side of it it is on.
- `{` and `}` move the focused pane alone to the workspace above or below, where it splits
  the focused pane as an open does.
- Opening a pane resizes only the pane it splits, closing one only the other side of its
  split, and focusing none ([0028](0028-pane-zoom.md) adds an exception for zoom).
- An open or a move that would leave a pane too small does nothing.
- A terminal shrunk below what the tree needs keeps the minimum sizes. The layout overflows
  right and down and is clipped, without overlapping.
- The `column-width` and `animation` settings and the `cycle-width` and `move-column-*`
  commands are gone. A file that uses them is rejected, like any unknown name. `r` is
  unbound.
- The status bar names every pane of the workspace, in tree order.

**Deviations from the plan.** The rule on which panes change size is only tested in views
that hold the tree. In a smaller one, a close can give room to any pane held at its minimum.

**Consequences.**

- Opening a pane now resizes a running program.
- Panes get small as they are added. There is no rotating a split, equalizing
  ([0042](0042-last-swap-equalize.md) adds it) or dragging a border, and the lines do not
  join at corners.
- Only panes of hidden workspaces are off screen.

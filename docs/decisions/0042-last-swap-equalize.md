# 0042: Last pane and workspace, swap, equalize

Status: accepted (2026-12-26); builds on [0013](0013-workspaces.md),
[0024](0024-split-tree.md) and [0028](0028-pane-zoom.md)

**Context.** There was no going back to where you just were, no changing the order of panes
and no undoing uneven sizes.

**Decision.**

- After the prefix, `last-pane` (`;`), `last-workspace` (`tab`), `swap-previous` (`<`),
  `swap-next` (`>`) and `equalize` (`e`). All can be rebound. Only the swaps repeat: the
  others toggle or do nothing the second time.
- The last pane is the second newest in the workspace's order of focus, so there is no new
  state. After a close it is the next most recent pane. It ends a zoom.
- The last workspace is the one switched or moved from, stored as its id, since positions
  change when a workspace is removed. Pressed twice, it returns. If that workspace has been
  removed, nothing happens.
- A swap exchanges the focused pane with the previous or next one in tree order. The splits
  keep their shares, the focus stays with the moved pane, and at most those two panes
  change size. It stops at the ends, as switching workspaces does.
- Equalizing weighs each split by the panes along its axis: `A | (B | C)` gives thirds and
  `A | (B over C)` halves. A split on the other axis counts as its larger side.
- A swap or an equalize that changes something ends a zoom, as a resize does.
- The help stays at 20 lines: `open` shares the line of `open right / below`, the two scroll
  lines are one, and the two last commands are on the focus and workspace lines.

**Consequences.**

- Even means to within a cell or so: the lines between panes and the rounding are not spread
  over the panes.
- Leaving the empty workspace at the bottom makes it the last one, as it is never removed.
- The hints after the prefix do not list the commands, as the default ones already fill 80
  cells ([0041](0041-names.md)). The help does.

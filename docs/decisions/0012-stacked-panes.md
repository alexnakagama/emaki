# 0012: Stacked panes

Status: superseded by [0024](0024-split-tree.md) (2026-12-25)

**Context.** [ADR 0006](0006-layout-behaviour.md) gave each column one pane. A column now
holds a stack of them, which the layout, the [core](0009-core-behaviour.md) and the
drawing have to agree on.

**Decision.**

- `Ctrl-b v` opens a pane below the focused one and focuses it. Panes do not move between
  columns.
- `k` and `j`, or up and down, move the focus within the stack. They stop at the ends and
  repeat without the prefix.
- Panes of a stack have equal heights, separated by a 1-row divider. Spare rows go to the
  top panes.
- `v` does nothing if any pane would get less than 1 row.
- If the terminal shrinks below that, every pane keeps 1 row and the stack shifts to show
  the focused one. `Placement.y` is therefore signed, like `x`.
- Each column remembers its focused pane, so `h` and `l` return to it.
- Closing a column's focused pane focuses the one above, or else the new first one. The
  column closes with its last pane.
- Only panes in the same stack are resized. Other columns never are.
- A divider is plain `─` and does not join the vertical separators with `├` or `┼`.
- Green marks only the focused pane's edges, so a vertical separator is green just along
  that pane's rows.

**Deviations from the plan.**

- `Ctrl-b =` was dropped from the inputs of the core's exhaustive test, which had reached
  11 s with `v` and `k` added.

**Consequences.**

- Up and down after the prefix are now bound, where they were swallowed before.
- There is no way to set a pane's height.

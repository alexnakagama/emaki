# 0013: Workspaces

Status: accepted (2026-12-24); moving columns superseded by
[0024](0024-split-tree.md); switching amended by
[0027](0027-workspace-slide.md)

**Context.** A session had one [strip of columns](0006-layout-behaviour.md). It now holds a
vertical list of them, which the layout and the [core](0009-core-behaviour.md) have to
agree on.

**Decision.**

- Workspaces are dynamic, as in niri: the last one is always empty, and any other empty one
  is removed once you leave it.
- `Ctrl-b J` and `K` go down and up. They stop at the ends and repeat without the prefix.
- `Ctrl-b 1` to `9` jump by position. A digit past the last workspace does nothing. Digits
  do not repeat, so the ones typed next reach the pane.
- `Ctrl-b }` and `{` move the focused column down and up, and repeat. It keeps its width
  and stack, lands right of the target's focused column, and focus follows it. Single panes
  do not move between workspaces.
- There is no workspace indicator; panes keep the full height.
- A pure type, `layout::Workspaces`, owns the list and keeps these rules.
- The session ends when no workspace has a pane, not when the active one is empty.
- Panes in hidden workspaces are resized with the terminal, as off-screen columns are.
  Switching and moving resize nothing.

**Deviations from the plan.**

- `l`, `Ctrl-b r` and `Ctrl-b k` were dropped from the inputs of the core's exhaustive test
  to keep its run time. Each has tests of its own.

**Consequences.**

- Closing the last pane of a workspace can leave a blank screen while other workspaces
  have panes. `c` opens a pane there, and `J` or `K` leave.
- Positions shift when an empty workspace is removed, so digits are not stable names.
- Input typed on an empty workspace is dropped.

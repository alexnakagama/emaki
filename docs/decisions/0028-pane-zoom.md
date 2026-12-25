# 0028: Pane zoom

Status: accepted (2026-12-25); amends [0024](0024-split-tree.md)

**Context.** Panes get small as they are added, and the split tree had no way to give one of
them the whole workspace for a while.

**Decision.** `zoom`, `z` after the prefix, makes the focused pane fill its workspace, and
`z` again brings the splits back unchanged.

- A workspace holds only a flag, which always means the focused pane. The tree is not touched.
- Zoom is per workspace and survives switching away, detaching and view changes.
- Only the zoomed pane is resized and drawn, without lines. The others keep the sizes of
  their splits, and the bar still names all of them.
- Moving the focus, opening a pane or changing a width or height ends the zoom and then acts.
  Splitting, finding a neighbour and resizing go by the split sizes, not the zoomed one. A
  command that changes nothing, such as a focus with no neighbour, leaves the zoom.
- Closing or moving away the zoomed pane ends the zoom, and so does moving a pane into the
  workspace. Another pane exiting does not, unless only one is left.
- With fewer than two panes `zoom` does nothing. The key does not repeat.
- The bar shows a `ZOOM` badge at its right end, before the mode or help. A narrow bar drops
  it with the rest of that end, and the prefix hints take its place.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- Focusing can now resize a pane: ending a zoom gives that pane its split size back.
- Switching to or from a zoom is not animated.
- A narrow terminal shows no sign of a zoom.

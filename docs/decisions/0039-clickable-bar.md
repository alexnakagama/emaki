# 0039: Clickable status bar

Status: accepted (2026-12-26); extends [0019](0019-mouse.md); amends
[0020](0020-visible-ui.md), whose bar could not be clicked

**Context.** The status bar names the workspaces and panes, but reaching one took the keys, or
a click on a pane that was on screen. The bar narrows in several steps and cuts names, so
where an item sits depends on the width, the titles and the session's name.

**Decision.**

- A left click on a workspace or pane in the bar goes to it. An item's click area includes
  the space on each side of it.
- `render::bar` says what is at a column, from the same spans it draws, so the narrowing rules
  are written once. Each pane the bar names carries its `PaneId`: an index could name another
  pane if the same read changed the layout.
- The core tests the click against the last scene drawn, not a fresh one, as that is what the
  user clicked.
- Clicking a pane that a zoom hides ends the zoom, as moving the focus by key does. A change
  of focus therefore goes through the core's resizing, so the pane that was zoomed is given
  its size back.
- Leaving a pane whose history is being read returns it to its live output first, for a click
  on a workspace too.
- Clicking the active workspace or the focused pane changes nothing, and keeps a zoom or
  scroll mode.
- Nothing else in the bar acts: the word `Workspace`, the session's name, the dividers,
  `ZOOM`, the mode and the help. The other buttons and the wheel do nothing there.
- The hints after the prefix are not clickable, and a click then only cancels the prefix. Nor
  is the bar while the search prompt covers it.
- There is no new setting: `mouse = false` turns this off with the rest of the mouse.

**Consequences.**

- What a narrow bar leaves out cannot be clicked. In its narrowest forms the panes are only
  numbers, or are not listed.
- With clients of different sizes ([0030](0030-client-views.md)), the columns tested are those
  of the bar laid out for the last scene. This was not checked by hand.

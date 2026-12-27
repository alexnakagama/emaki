# 0019: Mouse support

Status: accepted (2026-12-25); amended by [0040](0040-drag-resize.md)

**Context.** The host terminal was never asked for the mouse, so there was no way to click a
pane or scroll with the wheel, and programs that use the mouse got nothing. It closes what
[scroll mode](0014-scrollback.md), [selection](0017-select-and-copy.md) and
[host modes](0018-host-modes.md) left out.

**Decision.**

- On by default; `mouse = false` turns it off. While it is on, the host's own selection
  needs Shift.
- Render turns `?1002` and `?1006` on with each full frame, like `?2004`, and the client
  turns them off when it leaves. The protocol and its version do not change.
- The core decides what an event does, and stays pure. `PaneScreen::snapshot` sends it each
  pane's mouse modes as `PaneEvent::Mouse` when they change. This is unlike the `AtomicBool`
  of [0018](0018-host-modes.md), because `update` must choose between reporting and
  scrolling.
- `Keys` finds reports before the prefix and every mode. One cancels a prefix or a repeat,
  as a paste does, and in a paste it is text. A partial `ESC[<…` is held for the next read,
  which needs no timer because only a report starts so and its end always follows.
- A left click focuses the pane under it. If that moves the view, it only focuses, or a
  small hand movement would select or drag in a pane that slid under the pointer.
- A program that asked is told of events in its pane, in SGR or the legacy encoding. Drags
  and the release go to the pane that was pressed. While the focused pane is scrolled its
  events are ours and are not reported.
- The wheel moves 3 lines. It scrolls the focused pane if that is scrolled; else it goes to a
  program that asked; else, on the alternate screen (`?1007`), it sends 3 arrow keys, so
  `less` and `man` scroll; else turning it up focuses the pane and reads its history.
  Reports and arrows go to the pane under the pointer without focusing it.
- The wheel enters a browse mode, not scroll mode: the next key or paste returns to live
  output and is then handled as usual. Scroll mode by keys is unchanged.
- Releasing a drag copies and clears the selection. The view stays if the pane was already
  scrolled, else it goes live. A click without a drag copies nothing.

**Deviations from the plan.** One case it missed: turning the wheel over another pane during
a drag moves the focus, so the drag is dropped without copying. Otherwise its release would
end browse mode and leave the new pane scrolled while keys reach its program.

**Consequences.**

- Pressing a second button during a drag abandons the selection without copying it.
- Hover (`?1003`) is not mirrored: programs that ask for it get clicks and drags only.
- Dragging past a pane's top or bottom scrolls one line per motion event, and holding still
  does not, as the core has no clock.
- A key in the same read as the wheel tick that starts browsing is handled as live input.
- A report split inside `ESC[<` is read as keys, the limit of [0009](0009-core-behaviour.md).
- Mouse modes are as old as the pane's last snapshot.
- A client lost mid-drag leaves a reporting program without its release.
- `?1005` programs get the legacy encoding, and legacy reports past column or row 223 are
  dropped.
- There is no double-click to select a word, resizing by dragging a separator, or wheel over
  the strip. The wheel step is not configurable.

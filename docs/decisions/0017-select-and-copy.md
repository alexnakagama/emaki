# 0017: Select and copy

Status: accepted (2026-12-25)

**Context.** [Scroll mode](0014-scrollback.md) could read a pane's history but not copy from
it, and copies made by programs in panes were dropped. The core never sees pane text, and
[the render thread](0005-runtime-architecture.md) is the one that sends to the client.

**Decision.**

- Scroll mode always has a cursor, starting on the program's. The view scrolls only when the
  cursor would leave it, as in tmux. `k`, `j`, up and down move the cursor, which replaces
  0014's "move a line". Half and full pages move view and cursor together; `g` and `G` put
  the cursor in the first column of the oldest and the last line.
- `h`, `l`, left and right move by a cell, `w`, `b` and `e` by words, and `0`, `^` and `$`
  within the line. `v` selects characters and `V` lines: the same key again clears, the
  other one changes the kind and keeps the start. `y` copies and leaves; with nothing
  selected it only leaves. None of these keys can be configured.
- The cursor and the selection are `alacritty_terminal`'s vi mode and `Selection`, kept in
  `PaneScreen`. They already follow output, resizes and wide characters.
- `PaneScreen::snapshot` flips `inverse` on selected cells, so `Snapshot`, `compose` and
  `diff` do not change.
- `y` and a program's OSC 52 share one path: `Event::ClipboardStore`, `PaneEvent::Copy`,
  `RenderMsg::Copy`, then OSC 52 to the client's terminal. `Screen::scroll` keeps its
  signature and the core never holds the text.
- The render thread appends the sequence to the next frame. There is still one frame per
  ack, and the protocol and its version do not change.
- Copies from any pane are forwarded, focused or not. Only the clipboard is; the primary
  selection is dropped. Programs still cannot read the clipboard.
- `base64` becomes a direct dependency; `alacritty_terminal` already brought it in.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- Any program in any pane, on screen or not, can replace the host clipboard.
- The host terminal may ignore OSC 52 or need it enabled. emaki cannot tell, so `y` reports
  nothing. The tests check the bytes sent, not a real clipboard.
- Text over 4 MiB is dropped silently: a frame past the protocol's 16 MiB would end the
  connection.
- A copy with no client attached is dropped, and of several before one frame only the last
  is sent.
- A program that redraws or erases selected lines clears the selection, and at offset 0 live
  output still moves the text under the cursor.
- `Esc`, or the prefix, leaves the mode and drops the selection.
- The backend leaves its cursor in the history when a program swaps to the alternate screen,
  and reading it there panics, so `PaneScreen` clamps it before each step and snapshot.
- There is no mouse selection, block selection, search, internal paste buffer or copy
  command for hosts without OSC 52. Mouse selection came with [0019](0019-mouse.md), and search
  with [0023](0023-search.md).

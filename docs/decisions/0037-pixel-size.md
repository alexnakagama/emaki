# 0037: Pixel size

Status: accepted (2026-12-26)

**Context.** Programs that draw images need their pane's size in pixels, which they read from
the PTY's window size (`TIOCGWINSZ`) or ask for with `CSI 14 t`. The server has no terminal of
its own; only a client's terminal knows how large a cell is.

**Decision.**

- What travels is the size of a cell, `CellSize`, not of the window: each pane multiplies it by
  its own columns and rows. 0 means unknown.
- The client works it out from its terminal's `ws_xpixel / ws_col` and `ws_ypixel / ws_row`.
- It goes in a new message, `ClientMsg::Cell`, sent after `Hello` and before each `Resize`,
  not as a field of `Size`, which layout and core use and which needs no pixels. The protocol
  version is 4.
- The panes have the active client's cell size, as the view has its size
  ([ADR 0030](0030-several-clients.md)). With no client they keep the last one, and a new pane
  is told it right after it is spawned, like the colours.
- `Listener` holds the pane's size and cell size under one mutex, held while sending the PTY's
  new window size, because the core sets one and render the other. Neither locks the terminal
  there.
- An unknown cell size leaves `CSI 14 t` unanswered and the window's pixels at 0. So does, for
  the query, a product that overflows `u16`, which the backend's reply does not check.
- There is no config option.
- Rejected: asking the host with `CSI 14 t` or `CSI 16 t` when its window size has no pixels.
  It needs reply parsing in `server::host`; add it if a terminal turns out to need it.

**Deviations from the plan.** None.

**Consequences.**

- `CSI 16 t`, the size of a cell, stays unanswered: vte 0.15 drops it before the backend sees
  it, and answering would take a second parser on the PTY's output. Programs can divide the
  size in pixels by the size in cells, which `CSI 18 t` already gives.
- When the active client changes, the cell size reaches a pane before its new size, which goes
  through render. The program may see one mixed size and two `SIGWINCH`s; the last is right.
- Sessions of the old version must be ended first, as for every protocol change.

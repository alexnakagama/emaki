Status: done 2026-12-26
# Pixel size

**Goal:** A pane's program can learn its size in pixels, from the PTY's window size
(`TIOCGWINSZ`) and from `CSI 14 t`, as programs that draw images need.   **ADR:** 0037, written last

## Decisions
- What travels is the size of a cell, `CellSize`, not of the window: each pane multiplies it by
  its own columns and rows. 0 means unknown.
- The client works it out from its terminal's `ws_xpixel / ws_col` and `ws_ypixel / ws_row`.
- It goes in a new message, `ClientMsg::Cell`, not in `Size`, `Hello` or `Resize`: `Size` has
  about 100 literals, and layout and core have no use for pixels. `VERSION` becomes 4.
- The panes have the active client's cell size, as the view has its size. With no client they
  keep the last one, and a new pane is told it right after it is spawned, like the colours.
- `Listener` holds the pane's size and cell size under one mutex, held while sending
  `Msg::Resize`, because the core sets one and render the other. Neither locks the terminal there.
- An unknown cell size leaves `CSI 14 t` unanswered, as now, and the window's pixels at 0.
- Rejected: asking the host with `CSI 14 t` or `CSI 16 t` when its window size has no pixels.
  It needs reply parsing in `server::host`; add it if a terminal turns out to need it.

## Assumptions
- ⚠ `CSI 16 t` (cell size) stays unanswered: vte 0.15 drops it before the backend sees it, and
  answering would take a second parser on the PTY's output. Programs can divide the window size.
- `CSI 18 t` (size in cells) already works, in the backend.
- No config option.

## Touches
- `src/term.rs`, `src/term/{listener,screen,pane,pty}.rs`, `src/protocol.rs`, `src/client.rs`,
  `src/client/terminal.rs`, `src/server/{socket,runtime}.rs`, `tests/session.rs` (modify)
- `docs/architecture.md` (modify), `docs/decisions/0037-pixel-size.md` (new)

## Risks
- The backend's reply multiplies `u16`s unchecked, which panics in debug builds. The cell size
  comes from a client, so check the products before calling its formatter.
- When the active client changes, the cell size reaches a pane before its new size, which goes
  through render. The program may see one mixed size and two `SIGWINCH`s; the last is right.
- Sessions of the old version must be ended first, as for every protocol change.

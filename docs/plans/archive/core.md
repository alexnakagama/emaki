Status: done 2026-12-24
# Server core

**Goal:** a pure `server::core` that turns client input and pane exits into effects: prefix keys, pane lifecycle, focus, widths. No threads, sockets or PTYs.
**ADRs:** 0004 (prefix), 0005 (`update`), 0006 (layout).

## Decisions
- After `Ctrl-b`: `c` open, `x` close, `h`/`l`/arrows focus, `r` cycle width, `-`/`=` shrink/grow, `d` detach, `Ctrl-b` sends a literal one.
- Focus and width keys then repeat without the prefix until any other key, which goes to the pane. `Ctrl-b` starts a new prefix.
- An unbound key after the prefix is swallowed whole, including escape sequences such as F5.
- No parser state for a key split across reads: `Esc` must reach vim at once, without a timer. A split arrow is not recognised.
- When a program exits, its column closes; closing the last one emits `Exit`. A failed spawn is reported as `PaneExited`, so there is one path.
- `Dirty` goes straight from pane to render, never through core.
- Resizes come from comparing `Workspace::columns()` before and after each command, so off-screen panes are sized too.

## Assumptions
- ⚠ Input bytes go to panes unchanged. Core cannot see terminal modes, so render must later mirror the focused pane's modes (application cursor, bracketed paste) to the host terminal.
- ⚠ Until then, pasted text is parsed as keys: a pasted `Ctrl-b` acts as the prefix.
- New columns are `Width::Half`; shrink/grow moves 5 cells; one client. Titles, bells and configurable keys come later.

## Touches
- `src/server/core.rs`, `src/server/core/keys.rs` (new), `src/server.rs` (modify)
- `docs/decisions/0009-core-behaviour.md` (new), `docs/architecture.md` (modify)

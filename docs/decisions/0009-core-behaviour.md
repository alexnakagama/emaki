# 0009: Core turns events into effects

Status: accepted (2026-12-24)

**Context.** [ADR 0004](0004-prefix-keybindings.md) picks a prefix key and
[ADR 0005](0005-runtime-architecture.md) the shape of `update`. Neither says which keys
do what, how input is parsed or what happens when a pane ends.

**Decision.** `server::core` is pure: `update(&mut State, Event) -> Vec<Effect>`.

- After `Ctrl-b`: `c` opens, `x` closes, `h`/`l`/left/right focus, `r` cycles the
  width, `-`/`=` shrink or grow by 5 cells, `d` detaches, `Ctrl-b` sends a literal one.
- Focus and width keys then repeat without the prefix until any other key, which goes
  to the pane. `Ctrl-b` starts a new prefix.
- An unbound key after the prefix is swallowed whole, including escape sequences.
- A key split across two reads is not reassembled: `Esc` must reach the program at
  once, without a timer.
- New columns have half width. There is one client.
- When a program ends its column closes, and closing the last one emits `Exit`, after
  which events have no effects. A failed spawn is to be reported as `PaneExited`, so
  there is one path.
- `Resize` effects come from comparing every column's size before and after a change,
  so panes out of view are sized too.
- At most one `Draw`, last, and only when the scene changed.
- `Dirty` goes from the pane to render, never through core.

**Consequences.**

- A split arrow key after the prefix is not recognised.
- Input bytes reach panes unchanged. Core cannot see terminal modes, so render must
  later mirror the focused pane's modes (application cursor, bracketed paste) to the
  host terminal.
- Until then pasted text is parsed as keys, and a pasted `Ctrl-b` acts as the prefix.
  [ADR 0018](0018-host-modes.md) does both.
- Titles, bells and configurable keys are not handled yet.

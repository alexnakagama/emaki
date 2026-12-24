# 0007: A pane is two handles, one for the core and one for render

Status: accepted (2026-12-24)

**Context.** ADR 0005 forbids the core thread from locking a terminal. ADR 0002 puts
the backend behind a small trait. A single object for a pane would let the core call a
method that locks.

**Decision.**

- `term::spawn` returns `PaneInput` (writes, closes on drop, never locks) and
  `PaneScreen` (copies and resizes the terminal, locks).
- Only the screen side is a trait, `Screen`, so render can be tested with a fake.
  `PaneInput` is a plain struct.
- Events go to a callback. The caller captures its own pane id, so `term` does not
  depend on `layout`.
- `Exited` is sent from the drop of the wrapped PTY: once, after the last output, also
  when the backend's loop stops on an I/O error, for which it sends no event.
- The pane thread is not joined. Its result holds the PTY, whose drop waits for the
  child, and that must not happen on the caller's thread.

**Consequences.**

- The no-lock rule is part of the types: hand `PaneScreen` only to render.
- `resize` belongs to render, so a new size reaches the PTY through that thread.
- A child that ignores SIGHUP keeps its pane thread until it exits; there is no
  SIGKILL fallback.
- `spawn` can panic, not return an error, if the OS refuses a new thread.
- Sizes are clamped to at least 2 columns by 1 row, because the backend panics on a
  wide character in 1 column. `layout` allows 1, so render must clip.
- Programs see `TERM=xterm-256color`; there is no emaki terminfo entry.

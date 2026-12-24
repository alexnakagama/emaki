Status: done 2026-12-24
# Terminal and PTY module (`term`)

**Goal:** spawn a program in a PTY, send it input, resize it, and copy its screen into emaki's own types. No compositing, server or client yet.
**ADRs:** `docs/decisions/0002-alacritty-terminal-behind-trait.md`, `docs/decisions/0005-runtime-architecture.md`

## Decisions
- `spawn` returns two handles: `PaneInput` for the core (never locks) and `PaneScreen` for render (locks). The no-lock rule becomes part of the types.
- Only the screen side is a trait (`Screen`), so render can be tested with a fake. `PaneInput` is a plain struct with no alacritty types in its API.
- Events go to a callback, `Fn(PaneEvent)`. The caller captures the `PaneId`, so `term` does not depend on `layout`.
- `Exited` is sent from the PTY wrapper's `Drop`, exactly once, after the last output. The crate sends no event when its loop stops on an I/O error.
- The `EventLoop` join handle is dropped at once. Keeping it would move the PTY's blocking `Drop` (it waits for the child) onto our thread.
- Dependencies: `alacritty_terminal` 0.26 without default features, `polling` 3 (needed to name types in the PTY traits), `rustix` 1 with `termios` (resize without `unsafe`). The last two are already in its tree.

## Assumptions
- ⚠ Programs see `TERM=xterm-256color` and `COLORTERM=truecolor`; there is no emaki terminfo entry.
- ⚠ Sizes are clamped to at least 2 columns by 1 row, because the crate panics on a wide character at 1 column. `layout` allows 1, so render must clip.
- Scrollback size is a required option; `term` sets no default, so that question stays open.
- Deferred: scrolling and selection, mouse modes, clipboard, hyperlinks, underline colour, palette changes (OSC 4), and replies to colour or pixel-size queries.

## Touches
- `Cargo.toml`, `src/lib.rs`, `docs/architecture.md` (modify)
- `src/term.rs`, `src/term/cell.rs`, `src/term/screen.rs`, `src/term/listener.rs`, `src/term/pty.rs`, `src/term/pane.rs`, `docs/decisions/0007-term-handles.md` (new)

## Risks
- A child that ignores SIGHUP keeps its pane thread alive until it exits. There is no SIGKILL fallback yet.
- The crate panics if the OS refuses a new thread, and that would happen on the thread calling `spawn`.
- Exit, resize and shutdown were checked in a throwaway spike on Linux only; macOS is untested.
- `cargo test <filter>` passes when nothing matches, so check that each run reports at least one test.

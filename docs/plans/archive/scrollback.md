Status: done 2026-12-24
# Scrollback viewing
**Goal:** Read the focused pane's history from the keyboard in a tmux-like scroll mode, then return to live output.
**ADR:** builds on [0005](../../decisions/0005-runtime-architecture.md) (render thread owns scrolling) and [0009](../../decisions/0009-core-behaviour.md) (keys); new 0014 in the last task.
## Decisions
- `Ctrl-b [` enters; `Ctrl-b PageUp` enters and scrolls a page. In the mode: `k`/`j`/up/down a line, `Ctrl-u`/`Ctrl-d` half a page, `PageUp`/`PageDown` a page, `g`/`G` top/bottom, `q`/`Esc` leave. Other keys are swallowed whole.
- `Keys` owns the mode, the terminal owns the offset — core cannot lock a terminal, so it only sends steps and never learns the position. Reaching the bottom does not leave the mode.
- The prefix leaves scroll mode at once, before its command is read — covers every focus change without a nested key state.
- `PaneScreen` keeps a `scrolling` flag and `snapshot` returns to the bottom when it is unset — `Term::scroll_display` only reaches the active grid, so leaving while a program shows the alternate screen would otherwise strand the main grid scrolled.
- The position label is drawn by `compose` from `Snapshot::scroll` — no `Scene` change, so no extra `Draw`.
- `alacritty_terminal` already holds a scrolled view in place as output arrives (`grid/mod.rs:267`); add nothing for it.
## Assumptions
- ⚠ `Ctrl-b` in scroll mode always means the prefix (not page up), so an accidental press loses the position.
- Out of scope: mouse wheel, search, selection, copying, configurable keys or history size.
- The alternate screen has no history: the mode works there and shows `[0/0]`.
- The program's cursor stays on its own line and disappears once that line is scrolled out; `compose` already clips it.
## Touches
- `src/term.rs`, `src/term/screen.rs`, `src/server/core.rs`, `src/server/core/keys.rs`, `src/server/runtime.rs` (modify)
- `src/server/render/{compose,painter,worker}.rs` (modify)
- `docs/decisions/0014-scrollback.md` (new), `docs/architecture.md`, `CLAUDE.md` (modify)
## Risks
- An arrow or page key split across two reads looks like `Esc`: it leaves the mode and the rest reaches the program. Same limit as ADR 0009; record it.
- Pasting in scroll mode is parsed as keys: a `q` in the text leaves the mode and the remainder reaches the program. Needs bracketed paste, which ADR 0009 defers.
- Once history is full (10,000 lines), a view at the very top drifts as its lines are dropped.

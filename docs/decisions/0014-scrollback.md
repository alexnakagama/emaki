# 0014: Scrollback viewing

Status: accepted (2026-12-24); line movement and the lack of copying superseded by
[ADR 0017](0017-select-and-copy.md)

**Context.** Panes kept 10,000 lines of history that could not be read. The
[core](0009-core-behaviour.md) reads keys but never locks a terminal, and the
[render thread](0005-runtime-architecture.md) is the one that does.

**Decision.**

- `Ctrl-b [` enters scroll mode, and `Ctrl-b PageUp` enters it a page up.
- In the mode, `k`, `j`, up and down move a line (since 0017, a cursor), `Ctrl-u` and `Ctrl-d` half a page,
  `PageUp` and `PageDown` a page, and `g` and `G` go to the top and bottom. `q` or `Esc`
  leaves. Every other key is swallowed whole. Reaching the bottom does not leave.
- The prefix leaves the mode at once, before its command is read, so no focus change
  happens inside it. A focused pane that exits leaves it too.
- The mode belongs to the key parser and the position to the pane's terminal. The core
  sends steps (`Effect::Scroll`) and never learns where the view is.
- `PaneScreen` goes back to live output when it next copies a screen after `Stop`, not on
  `Stop` itself: only the active grid can be scrolled, so a main screen left scrolled
  behind the alternate one would stay there.
- `[offset/history]` is drawn over the right end of the pane's first row, from the
  snapshot. It is left out if it does not fit.
- A scrolled view stays on the same lines while output arrives, which `alacritty_terminal`
  does by itself.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- `Ctrl-b` is always the prefix, never page up, so pressing it by accident loses the
  position.
- An arrow or page key split across two reads looks like `Esc`: it leaves the mode and the
  rest reaches the program. The same limit as in [ADR 0009](0009-core-behaviour.md).
- Pasted text is read as keys: a `q` in it leaves the mode and the remainder reaches the
  program. Fixing it needs bracketed paste, which ADR 0009 defers
  (fixed by [0018](0018-host-modes.md)).
- Once the history is full, a view at the very top drifts as its lines are dropped.
- The alternate screen has no history; the mode works there and shows `[0/0]`.
- The mode outlives the client: one that attaches after another was lost mid-scroll finds
  the pane still scrolled.
- There is no mouse wheel, search, selection or copying (the last two came with 0017), and
  neither the keys nor the history size can be configured (the size can since
  [0015](0015-configuration.md)). The wheel came with [0019](0019-mouse.md), and search with
  [0023](0023-search.md).

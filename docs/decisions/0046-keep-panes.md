# 0046: Keep finished panes

Status: accepted (2026-12-27); amends [0044](0044-cli-control.md) and
[0045](0045-program-keys.md) (a pane closes when its program ends)

**Context.** A pane closed when its program ended, so the output of `-- cargo test`, or of a
key running `["ls"]`, was lost.

**Decision.** A pane opened with `keep` stays after its program ends, showing its last output
and exit status, until it is closed.

- It is chosen per program: `{ open = ["cargo", "test"], keep = true }` in `[keys]`, and
  `emaki run --keep <session> <command> -- <program>...`. `--keep` without a program is a
  usage error. `keep` defaults to false, so existing keys and scripts do not change.
- The table takes its entries in any order, with exactly one of `open`, `open-right` and
  `open-below`.
- The runtime decides: a kept pane's end is the core event `PaneEnded`, with the exit status,
  and any other stays `PaneExited`, which still means "close it". A program that cannot be
  started leaves no pane, kept or not.
- The runtime then drops the pane's `PaneInput` but not its screen. Nothing is written or
  pasted to it or told of the focus, and a reused process id is never asked for its
  directory. Scroll mode, search, copy and resizing still work.
- A kept pane's start directory is remembered, so a pane opened from a finished one starts
  there and not in the server's.
- Enter alone closes a finished pane, as `x` does. Other typing and pastes are dropped. The
  prefix keys and scroll mode are unaffected.
- A finished focused pane asks for legacy keys, or Enter would arrive encoded if the program
  left the kitty protocol on.
- The bar says `exited 1: name`, the status first so that cutting a long name keeps it, or
  the status alone with no name or title. Status 0 is shown too, a signal is
  `killed by signal 9` and an unknown status is `ended`.
- A focused pane also gets a notice naming Enter, which is seen without a bar. One that ends
  without the focus gets the activity mark instead, if `activity` is on.
- The protocol is at version 6: `Launch` carries `keep`.
- The pane's reader gives 0, not an error, for the `EIO` that Linux answers once the program
  has gone. `alacritty_terminal` keeps what it has read while the terminal is locked, and
  dropped it on that error, losing a program's last output.

**Deviations from the plan.** The plan took a kept pane to have its program's last output.
It could lose it, which the `EIO` change above fixes; a test ends 400 programs while drawing.

**Consequences.**

- A kept pane keeps the session alive, even as its last.
- The help does not say which keys keep.
- A program cannot be run again in its pane. That would be a later feature.
- A program that dies on the alternate screen leaves that screen, which has no history to
  scroll.
- Enter typed just as the program ends closes the pane and loses its output.
- The notice goes at the next input. With no status bar, nothing then says that the pane has
  finished.
- While render holds the lock, the pane's thread of an ended program retries until it gets it.
- The `EIO` case was measured on Linux only.
- Sessions still running speak version 5, so end them with the old binary before upgrading.

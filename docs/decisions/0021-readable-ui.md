# 0021: Named columns, key hints and grouped help

Status: accepted (2026-12-25)

**Context.** The bar of [0020](0020-visible-ui.md) showed numbers and brackets that had to be
explained, the keys after the prefix were visible only in the help, the help was one flat
list, and an empty workspace was a blank screen.

**Decision.**

- The bar reads `Workspace [1] 2 │ ‹ 1 sh │ 2 nvim │ 3 cargo test      ctrl-b ? help`.
  Brackets mark the active workspace, no longer the columns in view. A column out of view
  is grey, with `‹` or `›` for the side it is on.
- A column is named after its focused pane's title, else `shell`: a fixed word, as the core
  does not know the configured program. The name replaces the title at the bar's end. A
  stack shows one name.
- At the right is `REPEAT  no prefix needed` or `SCROLL  v select  y copy  q quit`, else the
  keys for help.
- A bar too narrow cuts names to 24 cells, then 12, then leaves only numbers, then no
  columns, then drops the word `Workspace` and the brackets, then the right end.
- After the prefix, `PREFIX` and key hints take the whole row. There is no popup, which
  would cover the panes on every command. A narrow row drops hints from the end, keeping
  `all keys` longest.
- An empty workspace says so in the middle of the strip, with the keys that open a pane or
  go up. It is drawn under the help, and without the status bar too.
- The help groups commands under Panes, Columns, Workspaces and Session, each heading saying
  what the thing is. Related commands share a line, so the default box fits 23 rows.
- Hints, the empty hint and the help come from the bound keys. A command without a key is
  left out. The hints and the empty hint name the first key of a command, the help all.
- There are still no title rows or borders on panes ([0006](0006-layout-behaviour.md)).

This replaces what [0020](0020-visible-ui.md) says of the bar's content and of the help's
list. The rest of it stands.

**Deviations from the plan.** The hint for opening below reads `split`, not `split below`,
so that the default hints through `scroll`, and `all keys`, fit 80 cells. The render thread
now receives the scene boxed, as clippy rejects the size of the enum variant.

**Consequences.**

- Every column's name is in the scene, so a background pane's title redraws the screen,
  which it did not before. Frame pacing bounds the rate.
- Many shells set a title such as `user@host:~/dir`, so several columns may look alike once
  cut.
- A line of the help with two commands keeps its text when only one has a key.
- The default hints past 80 cells, such as `detach`, show only on a wider terminal.

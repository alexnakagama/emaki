# 0041: Rename panes and workspaces

Status: accepted (2026-12-26); builds on [0021](0021-readable-ui.md),
[0023](0023-search.md) and [0039](0039-clickable-bar.md)

**Context.** The bar called a pane by its program's title, or `shell`, and a workspace only
by its number. Neither could be named.

**Decision.**

- `rename-pane` (`,`) names the focused pane and `rename-workspace` (`.`) the active
  workspace, after the prefix. Both can be rebound, and neither repeats.
- The name is typed at a prompt drawn like the search prompt, labelled with what it names.
- `Keys` opens the prompt as it reads the command, as with search, since the prefix, the
  name and Enter may arrive in one read.
- The prompt starts empty: `Keys` does not know the names, and the core acts only after the
  whole read.
- Enter sets the name, without surrounding blanks and cut to 256 characters like a title. A
  blank one clears it. Esc, or backspace on an empty prompt, changes nothing.
- The prefix key leaves the prompt for a command.
- A mouse press or the wheel closes the prompt and is swallowed, like the help, so the name
  cannot land on another pane. A paste at it is dropped.
- It also closes when the focused pane changes because a pane exited.
- A pane shows its given name, else its program's title, else `shell`. Titles are still
  recorded, so clearing a name brings back the latest one.
- Names are keyed by `PaneId` and `Workspace::id()`, never by position, so they follow
  moves.
- A named workspace reads ` 1 web `. Its name is cut and dropped at the same narrowing steps
  as pane names.
- Names live in the core's `State`: they survive detaching, not the end of the session.

**Consequences.**

- A name does not keep an empty workspace alive: it goes when the workspace is removed. The
  empty workspace at the bottom is never removed, so it keeps a name given to it.
- A pane exiting can close a workspace rename too.
- In an empty workspace the pane prompt opens, and Enter does nothing.
- Workspace names widen the bar, so pane names are cut sooner on narrow terminals.
- Without a status bar the prompt covers the last pane row, and names are not shown.
- The hints after the prefix do not list the commands, as the default ones already fill 80
  cells. The help does, and is now at its limit of 20 lines, so the next command must share
  a line.

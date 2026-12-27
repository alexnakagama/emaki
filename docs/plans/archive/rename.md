Status: done 2026-12-26
# Rename panes and workspaces
**Goal:** After the prefix, `,` names the focused pane and `.` the active workspace, typed at a prompt over the bar. The bar shows the names.
**ADR:** to write, `docs/decisions/0041-names.md`. Builds on 0021 (bar), 0023 (search prompt), 0039 (clickable bar).

## Decisions
- Commands `rename-pane` and `rename-workspace`, bindable like any other; neither repeats.
- `Keys` owns the prompt and enters it as it reads the command, as with search: prefix, name and Enter may arrive in one read.
- The prompt starts empty, not with the current name: `Keys` does not know the names, and the core acts only after the whole read.
- Enter sets the name; Enter on an empty prompt clears it. Esc, or backspace on an empty prompt, changes nothing.
- A mouse press or the wheel closes the prompt and is swallowed, like the help, so the name cannot land on another pane.
- Losing the focused pane closes the prompt. A paste at it is dropped, as at the search prompt.
- Pane name: set name, else program title, else `shell`. Titles are still recorded underneath, so clearing brings back the latest.
- Names are keyed by `PaneId` and by `Workspace::id()`, never by index, so they follow moves between workspaces.
- A named workspace reads ` 1 web `; its name is cut and dropped at the same narrowing steps as pane names.
- Names live in the core's `State` only: they survive detaching, not the end of the session.

## Assumptions
- ⚠ A name does not keep an empty workspace alive; it goes with the workspace when that is removed.
- With `status-bar = false` the prompt covers the last pane row, as search does.
- No entry in the hints after the prefix: the default ones already fill 80 cells (0021). The help lists both.

## Touches
- `src/server/render.rs`, `src/server/render/{prompt,compose,bar,painter}.rs` (modify)
- `src/server/core.rs`, `src/server/core/{keys,bindings}.rs` (modify)
- `docs/architecture.md` (modify), `docs/decisions/0041-names.md` (new)

## Risks
- The help grows from 18 lines to exactly its tested limit of 20 (`bindings.rs`, `help_groups_every_command`); the next command must share a line.
- Workspace names widen the bar, so pane names are cut sooner on narrow terminals.

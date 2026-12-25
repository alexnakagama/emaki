Status: done 2026-12-25
# Readable UI: named columns, key hints, grouped help
**Goal:** Someone who has never read the docs can tell what the bar shows, which columns are hidden, and which key to press next.   **ADR:** new 0021 (task 8); amends [0020](../../decisions/0020-visible-ui.md)
## Decisions
- Normal bar: `Workspace [1] 2 │ ‹ 1 sh │ 2 nvim │ 3 cargo test      ctrl-b ? help`. Brackets now mean the active workspace, no longer the columns in view.
- Each column is named after its focused pane's title, else `shell`. Accent = focused column; `‹ ` before or ` ›` after a grey name = hidden on that side.
- The separate title at the bar's end goes away: the focused column's name replaces it.
- After the prefix, key hints replace the whole bar row. No popup: it would cover the panes on every command.
- Hints come from the bound keys, so a changed config shows its own keys and unbound commands are left out.
- An empty workspace shows a centred hint, drawn over the strip, so it also works with `status-bar = false`.
- Help groups commands under Panes, Columns, Workspaces and Session, each heading saying what the thing is. Related commands share a line, so it fits 80x24.
- No per-pane title rows or borders (user's choice, ADR 0006). Panes keep their sizes.
## Assumptions
- ⚠ Many shells set a title such as `user@host:~/dir`; names are cut with `…`, so several columns may look alike.
- `shell` is a fixed word, not the configured program's name, which the core does not know.
- A stack shows only its focused pane's name.
- Keys, dimming, accent and sliding stay as they are.
## Touches
- `src/layout.rs`, `src/server/core.rs`, `src/server/core/bindings.rs` (modify)
- `src/server/render.rs`, `src/server/render/{bar,help,compose}.rs` (modify), `src/server/render/hint.rs` (new)
- `tests/session.rs`, `docs/architecture.md`, `docs/decisions/` (modify)
## Risks
- Titles change often in some programs (spinners). Every visible name is now in the scene, so background titles cause redraws too; the pacer should absorb it, check by eye.
- The title tests at `src/server/core.rs:1577-1613` assert that a background title draws nothing; that behaviour changes on purpose.

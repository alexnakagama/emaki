Status: done 2026-12-25
# Visible UI: status bar, focus, help
**Goal:** Show at a glance which pane is focused, where you are in the strip and workspaces, and which keys exist.   **ADR:** new 0020 (task 12); amends 0008 (colours), 0009/0010 (titles), 0015 (colours not configurable)
## Decisions
- Status bar is always the bottom row; `status-bar = false` removes it. The server draws it: the client holds no state.
- `State` lays panes out in `rows - 1`, and `Scene.view` stays the strip's size. `compose` draws the strip as today, then appends the bar row, so mouse and drawing coordinates do not move.
- Bar and help travel inside `Scene`; the core's existing "draw if the scene changed" check then redraws on a prefix press.
- Bar, left to right: workspaces `1 2`, columns `1 [2 3] 4` (brackets = in view, accent = focused), title; right-aligned: `PREFIX` / `REPEAT` / `SCROLL  y copy  q quit`, else `ctrl-b ? help` with the configured keys.
- Unfocused panes get `Attrs::dim` on every cell, which keeps their colours. No border (ADR 0006).
- `accent` is one of the terminal's 16 colour names, default `green` (today's colour). It colours lines, the scroll position, the bar's active items and the help border.
- Help is a `Keys` mode: any key or mouse press closes it and is swallowed. A paste closes it and still reaches the pane.
- `unicode-width` becomes a direct dependency (already in `Cargo.lock`), for titles.
## Assumptions
- The trailing empty workspace is listed only while active.
- A host of 1 row gets no bar.
- Help lists prefix keys only; scroll mode's fixed keys are not listed.
- Bar items are not clickable, and bells stay ignored.
- ⚠ No setting to turn dimming off.
## Touches
- `src/layout.rs`, `src/layout/workspaces.rs`, `src/config.rs`, `Cargo.toml` (modify)
- `src/server/core.rs`, `src/server/core/{bindings,keys}.rs`, `src/server/runtime.rs` (modify)
- `src/server/render.rs`, `src/server/render/{compose,painter,worker}.rs` (modify), `src/server/render/{bar,help}.rs` (new)
- `tests/session.rs`, `docs/` (modify)
## Risks
- Titles are untrusted: a control character in a `Cell` would reach the host terminal raw. Strip them in the core.
- Some terminals render SGR 2 (dim) weakly or not at all, or barely on `Default` foreground; check by eye in the user's terminal.
- With the bar on by default, core, runtime, daemon, socket and session tests that assume full-height panes break. Task 9 pins unit tests to `status_bar: false`.
- Changing focus now repaints both panes, not just the lines between them.

Status: done 2026-12-25
# Pane zoom
**Goal:** `prefix z` makes the focused pane fill its workspace, and `z` again brings the splits back unchanged.
**ADR:** new 0028 (task 6); amends [0024](../../decisions/0024-split-tree.md).
## Decisions
- `Workspace` holds `zoomed: bool`, always meaning the focused pane — no second id to keep in step. The tree is never touched.
- Zoom is per workspace and survives switching away, detaching and view changes.
- `panes()` still yields every pane, the zoomed one at the view's size and the rest at their tree size — so `core::sizes` resizes only the zoomed pane, and the bar still lists all.
- New `visible()` yields what is on screen; `Scene`, `pane_at` and `core::placement` use it. `lines()` is empty while zoomed.
- Splitting, neighbour search and resizing keep working on the tree areas (`areas`, `focused_area`), not the zoomed size.
- Moving the focus, opening a pane or moving a line ends the zoom and then acts (user's choice). A command that changes nothing (no neighbour, no room, no line) leaves it.
- Closing or moving away the zoomed pane ends it. Another pane exiting does not, unless only one is left.
- Command `zoom`, default key `z`, does not repeat. With fewer than two panes it does nothing.
- The bar shows a `ZOOM` badge at its right end, before the mode or help; a narrow bar drops it with the rest of that end.
## Assumptions
- No animation: `Scene.workspace` stays the same, so the slide does not start.
- ⚠ A pane moved into a zoomed workspace ends that zoom, since it splits the pane there.
- `zoom` joins the prefix hints after `focus`; the default hints up to `scroll` still fit 80 columns exactly.
## Touches
- `src/layout.rs`, `src/layout/workspaces.rs` (tests), `src/server/core.rs`, `src/server/core/bindings.rs` (modify)
- `src/server/render.rs`, `src/server/render/{bar,compose,painter}.rs` (modify), `tests/session.rs`
- `docs/architecture.md`, `docs/decisions/{0024,0028}`, `CLAUDE.md` (hard rule wording)
## Risks
- "Focusing resizes none" gains an exception: ending a zoom resizes the pane that was zoomed. Focus commands skip `State::resize` today; missing one leaves a program at the wrong size.
- The exhaustive layout test takes 7 s with 19 ops at depth 5; a 20th adds about 30%.

# Tasks: workspaces
Status: not started

- [ ] 1. Split taking and inserting a column out of `close` and `open`
  - edit: `src/layout.rs` | read: `src/layout.rs:69-139`, `src/layout.rs:338-352`
  - contract: private `Workspace::take(&mut self, at: usize) -> Column` (any column, since `close` may remove an unfocused one) and `Workspace::insert(&mut self, column: Column)`; insert goes right of focus and focuses it; existing behaviour unchanged
  - done: `cargo test layout::`
- [ ] 2. Add `Workspaces` with opening, closing and switching (after: 1)
  - edit: `src/layout/workspaces.rs` (new), `src/layout.rs` | read: `src/layout.rs:1-68`, `src/layout.rs:220-275`
  - contract: `new(cols: u16, rows: u16) -> Self`, `active(&self) -> &Workspace`, `is_empty(&self) -> bool` (no panes anywhere)
  - contract: `change<R>(&mut self, f: impl FnOnce(&mut Workspace) -> R) -> R` edits the active one, then restores the invariants
  - contract: `close(&mut self, pane: PaneId) -> bool` searches all; `set_view(&mut self, cols: u16, rows: u16)` applies to all
  - contract: `panes(&self) -> impl Iterator<Item = Placement>` covers all; `focused` is per workspace
  - contract: `switch_up`, `switch_down`, `switch_to(at: usize)`, all `-> bool`; `false` if nothing changed
  - invariants: last is empty; no other is, except the active one; removals above keep the same workspace active
  - done: `cargo test layout::workspaces`
- [ ] 3. Move the focused column between workspaces (after: 2)
  - edit: `src/layout/workspaces.rs` | read: `src/layout.rs:683-860` (exhaustive test pattern)
  - contract: `move_column_up(&mut self) -> bool`, `move_column_down(&mut self) -> bool`; `false` at the top or on an empty workspace
  - contract: a lone column moved down into the last workspace ends up where it was
  - test: a short-sequence exhaustive test checks the invariants, no lost or duplicate panes, and unchanged pane sizes
  - done: `cargo test layout::workspaces`

--- session cut: layout -> core ---

- [ ] 4. Hold `Workspaces` in `State`, without new keys (after: 2)
  - edit: `src/server/core.rs` | read: `src/server/core.rs:48-200`
  - contract: `State.workspaces: Workspaces`; `sizes(&Workspaces)`; `Exit`, `draw` and both guards in `update` use `is_empty()`
  - contract: an empty active workspace draws a `Scene` with its view and no panes
  - done: `cargo test server::core::`
- [ ] 5. Bind the keys and run the commands (after: 3, 4)
  - edit: `src/server/core/keys.rs`, `src/server/core.rs` | read: `src/server/core/keys.rs:10-140`, `src/server/core.rs:97-124`
  - contract: `Command::{WorkspaceUp, WorkspaceDown, Workspace(usize), MoveColumnUp, MoveColumnDown}`; `b'1'..=b'9'` give index 0 to 8; only `Workspace(_)` does not repeat
  - test: a pane exiting in a hidden workspace; closing the last pane here but not elsewhere; typing on an empty workspace; a digit after `J` reaching the pane
  - done: `cargo test server::core::`
- [ ] 6. Cover workspaces in core's exhaustive test (after: 5)
  - edit: `src/server/core.rs` | read: `src/server/core.rs:426-517`
  - contract: `Model::check` compares all workspaces' panes and the active scene; inputs include `J`, `K` and `}`; no slower than before
  - done: `cargo test server::core::tests::effects_match`

--- session cut: core -> render and runtime ---

- [ ] 7. Test drawing an empty workspace and returning to a full one (after: 5)
  - edit: `src/server/render/painter.rs`, `src/server/runtime.rs` | read: `src/server/render/painter.rs:89-212`, `src/server/runtime.rs:374-420`
  - contract: a scene without panes paints blank with no cursor; output made while hidden shows on return
  - contract: end to end, `J`, `c`, type, `K` shows the first shell again; no production change expected
  - done: `cargo test server::render::painter && cargo test server::runtime`

## Fresh session
- [ ] 8. Write `docs/decisions/0013-workspaces.md` from `git diff` and the plan; update `docs/architecture.md` (status, keys, core, milestones) and the status in `CLAUDE.md`; archive the plan
  - done: the docs record shipped behaviour and deviations, and the full verify command in `CLAUDE.md` passes

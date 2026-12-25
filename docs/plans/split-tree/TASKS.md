# Tasks: split tree layout
Status: not started

Tasks 1-5 strip features from the old layout, so that the swap in 7 stays small. Each leaves the tests passing.

- [ ] 1. Remove the slide
  - edit: `src/server/render/slide.rs` (delete), `src/server/render/painter.rs`, `src/server/render/worker.rs`, `src/server/render.rs`, `src/server/runtime.rs` | read: `src/server/render/painter.rs:20-160`, `src/server/render/worker.rs:160-205`, `src/server/render.rs:100-130`
  - contract: `render::run(messages, mouse, accent)`, `Painter::new(mouse, accent)`, `set_scene(scene)`; `Scene::shifted` goes, panes outside the view are still not copied
  - done: `cargo test --lib server::render`
- [ ] 2. Remove the `animation` setting
  - edit: `src/config.rs`, `src/server/core.rs`
  - contract: `Settings` without `animation`; `animation = 0` in a file is an unknown field
  - done: `cargo test --lib config`
- [ ] 3. Remove width presets
  - edit: `src/layout/width.rs` (delete), `src/layout.rs`, `src/config.rs`, `src/server/core.rs`, `src/server/core/bindings.rs`, `src/server/core/keys.rs`, plus test callers of `open` in `src/layout/workspaces.rs` and `src/server/render*`
  - contract: `Workspace::open(pane) -> bool`, half the view until 7; `Settings::column_width`, `set_width`, `cycle_width`, `Command::CycleWidth` and the `r` key go
  - done: `cargo test --lib`
- [ ] 4. Name panes, not columns, in the status bar
  - edit: `src/server/render/bar.rs`, `src/server/render.rs`, `src/server/core.rs` | read: `src/server/render/bar.rs:115-150`, `src/server/core.rs:514-545`
  - contract: `Bar::panes: Vec<BarPane>`, `BarPane { name: String, focused: bool }`; `ColumnMark`, `Workspace::columns` and the `‹ ›` marks go
  - done: `cargo test --lib bar`
- [ ] 5. Describe borders as lines of any length
  - edit: `src/layout.rs`, `src/server/render.rs`, `src/server/render/compose.rs` | read: `src/server/render/compose.rs:158-205`
  - contract: `Side { Right, Below }`; `Line { side: Side, x: i32, y: i32, len: u16 }` (`Right` is vertical); `Workspace::lines()` and `Scene::lines` replace separators and dividers; accent only on cells touching the focused pane
  - done: `cargo test --lib compose`

--- session cut: old strip trimmed -> new layout ---

- [ ] 6. Add the split tree (after: 5)
  - edit: `src/layout/tree.rs` (new), `src/layout.rs` (`mod tree;`)
  - contract: `Area { x: i32, y: i32, cols: u16, rows: u16 }`; `Tree::{new(PaneId), split(&mut self, at, new, Side) -> bool, remove(self, PaneId) -> Option<Tree>, resize(&mut self, PaneId, Side, delta: i16, Area) -> bool, areas(Area) -> Vec<(PaneId, Area)>, lines(Area) -> Vec<Line>}`
  - contract: each side gets at least what its subtree needs; panes and lines never overlap, and fill the view when it is big enough
  - done: `cargo test --lib layout::tree`
- [ ] 7. Put `Workspace` on the tree (after: 6)
  - edit: `src/layout.rs`, `src/layout/workspaces.rs`, `src/server/core.rs` | read: `src/layout.rs:70-420`, `src/layout/workspaces.rs:95-130`, `src/server/core.rs:197-225`
  - contract: fields `id`, `tree: Option<Tree>`, `recent: Vec<PaneId>` (last is focused), view size; scroll, columns and `visible()` go
  - contract: `open(pane) -> bool` (automatic side), `open_right`, `open_below`, `adjust_width(i16)`, `adjust_height(i16)`; focus methods keep their signatures
  - contract: `Workspaces::move_pane_up/down() -> bool`; checks for room before taking the pane; `State::open` and moves go through `State::resize`
  - done: `cargo test --lib`
- [ ] 8. Test the new hard rule over every short sequence (after: 7)
  - edit: `src/layout.rs` (tests)
  - contract: over open, close, focus and resize: no overlap, full coverage, and only the allowed panes change size
  - done: `cargo test --lib layout`
- [ ] 9. Commands, keys and help (after: 7)
  - edit: `src/server/core/bindings.rs`, `src/server/core/keys.rs`, `src/server/core.rs` | read: `src/server/core/bindings.rs:11-109`, `src/server/core/bindings.rs:434-462`
  - contract: add `open-right`, `shrink-height`, `grow-height`; rename `move-column-*` to `move-pane-*`; help groups Panes, Workspaces, Session
  - done: `cargo test --lib server::core`
- [ ] 10. Test splitting end to end (after: 9)
  - edit: `tests/session.rs` | read: `tests/session.rs:417-441`
  - contract: after `Ctrl-b s` both shells are on screen and `stty size` in the first reports the smaller width
  - done: `cargo test --test session`, then the full verify command

## Fresh session
- [ ] 11. Write `docs/decisions/0024-split-tree.md`, mark 0006, 0012 and 0016 superseded, and update `docs/architecture.md`, `docs/decisions/0003-pure-layout-module.md` and `CLAUDE.md` (description, status, hard rule)
  - done: `grep -rniE 'niri|strip|column-width|cycle-width|slide' CLAUDE.md docs/architecture.md` finds nothing stale

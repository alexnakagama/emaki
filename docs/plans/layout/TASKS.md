# Tasks: pure layout module
Status: not started

- [ ] 1. Add width types and resolution
  - edit: `src/lib.rs`, `src/layout.rs` (new), `src/layout/width.rs` (new)
  - contract: `enum Width { OneThird, Half, TwoThirds, Full, Cells(u16) }`; `Width::resolve(self, view_cols: u16) -> u16`, always at least 1
  - done: `cargo test layout::width` (tests cover 80, 81, 1 and `u16::MAX` columns)
- [ ] 2. Add `Workspace` with open, close and focus
  - edit: `src/layout.rs`
  - contract: `struct PaneId(pub u64)`; `Workspace::new(cols: u16, rows: u16)`, with sizes raised to at least 1
  - contract: `open(&mut self, PaneId, Width) -> bool`, `close(&mut self, PaneId) -> bool`, `focus(&mut self, PaneId) -> bool`; false means nothing changed (duplicate or unknown pane)
  - contract: `focus_left(&mut self) -> bool`, `focus_right(&mut self) -> bool`, `focused(&self) -> Option<PaneId>`
  - done: `cargo test layout::tests::focus` (test names start with `focus_`)
- [ ] 3. Add the viewport and placements
  - edit: `src/layout.rs`
  - contract: `struct Placement { pane: PaneId, x: i32, cols: u16, rows: u16, focused: bool }`
  - contract: `columns(&self) -> impl Iterator<Item = Placement>` covers every column, so the core can size off-screen PTYs; `visible(&self)` returns only those overlapping the view
  - contract: `set_view(&mut self, cols: u16, rows: u16)` re-resolves widths, then follows focus
  - done: `cargo test layout::tests::view` (test names start with `view_`)
- [ ] 4. Add resizing of the focused column
  - edit: `src/layout.rs`, `src/layout/width.rs`
  - contract: `set_width(&mut self, Width) -> bool`; `cycle_width(&mut self) -> bool` moves to the next wider preset, wrapping after `Full`
  - contract: `adjust_width(&mut self, delta: i16) -> bool` stores `Cells(resolved + delta)`, clamped to `1..=view`
  - done: `cargo test layout::tests::resize` (test names start with `resize_`)
- [ ] 5. Check invariants over every short operation sequence, with no new dependency
  - edit: `src/layout.rs`
  - contract: after each step, the focused column is fully visible, focus is `None` only when empty, the view is within the strip, and open/close/focus leave other widths unchanged
  - done: `cargo test layout::tests::invariants`

## Fresh session
- [ ] 6. Record the behaviour, then run the full verify command from `CLAUDE.md`
  - edit: `docs/decisions/0006-layout-behaviour.md` (new), `docs/architecture.md` (mark `layout` as existing)
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

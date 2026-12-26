# Tasks: Drag separators to resize
Status: not started

- [ ] 1. Find and move a split's line in the tree
  - edit: `src/layout/tree.rs`, `src/layout.rs` | read: `src/layout/tree.rs:73-96`, `src/layout/tree.rs:154-250`, `src/layout.rs:36-55`
  - contract (`layout.rs`, beside `Line`): `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub struct Border { pub first: PaneId, pub second: PaneId }`
  - contract: `Tree::border_at(&self, col: i32, row: i32, area: Area) -> Option<Border>` — first leaf of each side; `None` off the lines
  - contract: `Tree::drag(&mut self, border: Border, col: i32, row: i32, area: Area) -> bool` — uses `col` for `Side::Right`, `row` for `Below`; `false` if unmoved or either pane is missing
  - contract: `Split::set_first(&mut self, wanted: i32, area: Area) -> bool` (private) — clamping moved out of `resize_in`, which calls it
  - contract: `walk` passes `(&Split, Line)` to its line callback; `area` goes through `spread`, as in `lines`
  - tests: outer and nested line; both clamps, then back; unknown pane; `resize` tests unchanged
  - done: `cargo test --lib layout::tree`
- [ ] 2. Expose both on `Workspace`
  - edit: `src/layout.rs` | read: `src/layout.rs:216-310`, `src/layout.rs:478-505`
  - contract: `pub fn border_at(&self, col: u16, row: u16) -> Option<Border>` — `None` while zoomed or outside the view
  - contract: `pub fn drag(&mut self, border: Border, col: u16, row: u16) -> bool` — `false` while zoomed
  - tests: the cells `pane_at` misses at (40, 0) and (41, 12); zoomed; a line past a too-small view
  - done: `cargo test --lib layout::`

--- session cut: layout -> server core ---

- [ ] 3. Drag a line from the core
  - edit: `src/server/core.rs` | read: `src/server/core.rs:180-203`, `src/server/core.rs:349-411`, `src/server/core.rs:535-625`, `src/server/core.rs:1542-1675`
  - contract: `Grab::Border(Border)`; set in `press` for button 0 when `pane_under` is `None` and `border_at` is `Some`
  - contract: `follow` calls `self.resize(effects, |w| { w.change(|w| w.drag(border, mouse.col, mouse.row)); })`; `release` only clears the grab
  - contract: `Grab::pane()` no longer fits; `drop_lost_grab` keeps a `Border` only while `placement` finds both panes
  - tests: drag emits `Effect::Resize` for both panes then `Draw`; focus unchanged; press and release alone emit nothing; other buttons do not grab; motion after release does nothing; scroll mode kept
  - tests: extend `a_grab_ends_with_its_pane_its_workspace_or_its_client` to a border, plus zoom (`\x02z`) mid-drag
  - done: `cargo test --lib server::core::tests::pointer`
- [ ] 4. Verify, then try it by hand
  - contract: nested splits, a drag past the minimum and back, `vim` beside a shell; record what the two risks in `PLAN.md` turned out to be
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

## Fresh session
- [ ] 5. Write `docs/decisions/0040-drag-resize.md` from `git diff` + `PLAN.md`, and update the docs it changes
  - edit: also the status lines of `0019-mouse.md` and `0024-split-tree.md`, and "Mouse" in `docs/architecture.md` | read: `docs/decisions/0039-clickable-bar.md`
  - done: records shipped behaviour, deviations and the manual check; then move this folder's plan to `docs/plans/archive/drag-resize.md`, as earlier plans were

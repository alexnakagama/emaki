# Tasks: clickable status bar
Status: not started

- [ ] 1. Make the bar say what is at a column
  - edit: `src/server/render/bar.rs`, `src/server/render.rs`, `src/server/core.rs` (only the `BarPane` literal at 619) | read: `src/server/render/bar.rs:16-101,112-125,158-187,318-346`, `src/server/render.rs:20-26,75-82`
  - contract: `BarPane` gains `pub pane: PaneId`
  - contract: `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum BarTarget { Workspace(usize), Pane(PaneId) }`; the index counts from 0
  - contract: `pub fn bar_target(bar: &Bar, cols: u16, col: u16) -> Option<BarTarget>` — `None` in `BarMode::Prefix`, off any item, or `col >= cols`
  - contract: `Span` gains `target: Option<BarTarget>`; the `LEFT` loop moves out of `draw_ends` into a helper both use; `bar_target` passes `Theme::default()`, as colours do not change widths
  - contract: `render.rs` re-exports both with `pub(super) use bar::{BarTarget, bar_target}`; unused until task 2
  - tests: every narrow form, a wide-character name, a cut name, a named session, the right end, the prefix
  - done: `cargo test --lib server::render::bar`

--- session cut: render -> core ---

- [ ] 2. Focus a pane clicked in the bar (after: 1)
  - edit: `src/server/core.rs` | read: `src/server/core.rs:349-424,612-655,1288-1358,2067-2088,2247-2255`
  - contract: `fn bar_under(&self, mouse: Mouse) -> Option<BarTarget>` — uses `self.scene`; needs a bar, no `prompt`, and `mouse.row == scene.view.rows`
  - contract: `press` with button 0 checks it after clearing `grab`, and returns without setting a new one
  - contract: act on `Pane(id)` only if `active().panes()` has it and it is not focused (`placement()` misses panes hidden by a zoom)
  - contract: `State::focus` changes the focus through `self.resize`, so ending a zoom emits `Resize` before `Focus`
  - tests in `mod bar`, 80x24, two panes: 0-based columns are `Workspace ` 0-9, ` 1 ` 10-12, `│` 13, ` 1 shell ` 14-22, ` 2 shell ` 23-31. Cover a click, zoomed, scrolled, prefix, search prompt, right button. `a_click_on_the_bar_focuses_nothing` clicks the word `Workspace`; rename it to say so
  - done: `cargo test --lib server::core::tests::bar`
- [ ] 3. Switch to a workspace clicked in the bar (after: 2)
  - edit: `src/server/core.rs` | read: `src/server/core.rs:406-445`, `src/layout/workspaces.rs:94-103`
  - contract: `fn leave_history(&mut self, effects: &mut Vec<Effect>)` — the `Scroll::Stop` and `keys.focus_lost()` part of `focus`, shared by both
  - contract: `Workspace(at)` calls it, then `workspaces.switch_to(at)` and `tell_focus`; does nothing if `at` is already active
  - tests: switch with ` 1 ` at 10-12 and ` 2 ` at 13-15; no `Resize`; from scroll mode `Stop` goes to the old pane; the active one keeps scroll mode
  - done: `cargo test --lib server::core::tests::bar`

## Fresh session
- [ ] 4. Write `docs/decisions/0039-clickable-bar.md` from `git diff` + `PLAN.md`
  - edit: also the status line of `docs/decisions/0020-visible-ui.md` (amended by 0039) and `docs/architecture.md:65`
  - done: records shipped behavior and deviations from `PLAN.md`; then `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

# Tasks: last pane and workspace, swap, equalize
Status: not started

- [ ] 1. Add swap and equalize to the tree
  - edit: `src/layout/tree.rs` | read: `src/layout/tree.rs:67-141`, `:252-262`, `:317-333`, `:379-459`
  - contract: `pub fn swap(&mut self, a: PaneId, b: PaneId) -> bool` — `false`, changing nothing, if equal or either is missing
  - contract: `pub fn equalize(&mut self)` — each split gets `cells` = weight of `first`, `of` = sum of both weights
  - contract: `fn weight(&self, axis: Side) -> u16` — pane 1; same axis adds; other axis takes the max
  - tests: thirds for `A | (B | C)`, halves for `three()`, swap across depths keeps the areas
  - done: `cargo test --lib layout::tree::tests::`
- [ ] 2. Add last pane, swap and equalize to a workspace
  - edit: `src/layout.rs` | read: `src/layout.rs:144-244`, `:340-357`, `:378-478`, `:597-831`
  - contract: `pub fn focus_last(&mut self) -> bool` — through `focus`, so it ends a zoom; `false` with under 2 panes
  - contract: `pub fn swap_previous(&mut self) -> bool`, `pub fn swap_next(&mut self) -> bool` — `false` at the ends; `recent` unchanged; ends a zoom
  - contract: `pub fn equalize(&mut self) -> bool` — `true` and ends a zoom only if `areas()` changed
  - tests: add `FocusLast`, `SwapNext`, `Equalize` to `Op`, `OPS`, `apply` and `check_sizes` (last: no resize; swap: only the two panes; equalize: any)
  - done: `cargo test --lib layout::tests::`
- [ ] 3. Remember the last workspace
  - edit: `src/layout/workspaces.rs` | read: `src/layout/workspaces.rs:7-25`, `:81-189`, `:363-477`
  - contract: field `last: Option<u64>`, the id of the workspace left; set in `switch_to` and `move_pane`; `tidy` clears it if that workspace is gone
  - contract: `pub fn switch_last(&mut self) -> bool` — through `switch_to`; `false` if there is none
  - tests: there and back; a workspace removed above it; the last one emptied and removed; add `SwitchLast` to `Op`, `OPS`, `apply` and the `switches` match, and check `last` is listed and not active
  - done: `cargo test --lib layout::workspaces::tests::`

--- session cut: layout -> server ---

- [ ] 4. Add the commands, keys and help, and run them
  - edit: `src/server/core/bindings.rs`, `src/server/core.rs`, `tests/session.rs` | read: `src/server/core/bindings.rs:10-97`, `:238-292`, `:455-496`, `:604-636`, `src/server/core.rs:259-317`, `:1116-1135`, `:1400-1454`, `:1970-2010`, `tests/session.rs:645-650`
  - contract: `Command::{LastPane, LastWorkspace, SwapPrevious, SwapNext, Equalize}`; `NAMES` has 28 entries; `repeats` is `false` for `LastPane`, `LastWorkspace`, `Equalize`
  - contract: defaults `;` `\t` `<` `>` `e`, in that order
  - contract: help lines `open / right / below`, `focus up / down / last`, `swap with the previous / next`, `even out sizes`, workspaces `above / below / last`, `scroll mode / up a page`; `help().len()` is 20
  - contract: `run` uses `self.change` for the four pane commands; `LastWorkspace` calls `switch_last` directly, as `WorkspaceUp` does
  - tests: in core, each key's effects: swap resizes at most the two panes, last pane while zoomed ends the zoom, last workspace only draws; update the strings at `bindings.rs:633` and `tests/session.rs:647`
  - done: `cargo test --lib server::core:: && cargo test --test session`

## Fresh session
- [ ] 5. Document it, from `git diff` and `PLAN.md`
  - edit: `docs/decisions/0042-last-swap-equalize.md` (new), `docs/architecture.md` (keys at 37-63, commands at 124-127), `docs/decisions/0024-split-tree.md` (status, and the "no equalizing" consequence at 43)
  - contract: records shipped behaviour and deviations from `PLAN.md`; then move this plan to `docs/plans/archive/last-swap-equalize.md` in the form of `rename.md`
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

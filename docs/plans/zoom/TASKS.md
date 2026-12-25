# Tasks: pane zoom
Status: not started

- [ ] 1. Add zoom to `Workspace`, with unit tests
  - edit: `src/layout.rs` | read: `src/layout.rs:59-290`, `src/layout.rs:320-475`
  - contract: `toggle_zoom(&mut self) -> bool` — false with fewer than two panes
  - contract: `is_zoomed(&self) -> bool`; `visible(&self) -> impl Iterator<Item = Placement>` — only the zoomed pane, else all
  - contract: `panes()` gives the zoomed pane `view_area()`; `lines()` empty and `pane_at` uses `visible()` while zoomed
  - contract: `open_on`, `focus`, `adjust` clear it only when they succeed; `close` if the pane was focused or one is left
  - done: `cargo test --lib layout::tests::zoom` (name the tests `zoom_*`)
- [ ] 2. Cover zoom in the exhaustive test, and moving panes between workspaces
  - edit: `src/layout.rs`, `src/layout/workspaces.rs` (tests only) | read: `src/layout.rs:475-625`, `src/layout/workspaces.rs:154-306`
  - contract: `Op::ToggleZoom`; it may resize only the focused pane, and `check` asserts zoomed implies two or more panes
  - contract: `rects` uses `visible()`; the `holds(before)` guard in `check_sizes` must judge the tree areas, not the zoomed view
  - contract: in `check_sizes` a pane zoomed before the op may change size in any op
  - contract: `move_pane_*` ends the zoom of both workspaces; switching away and back keeps it
  - done: `cargo test --lib layout`

--- session cut: layout -> server ---

- [ ] 3. Add the bar's badge and draw only visible panes
  - edit: `src/server/render.rs`, `src/server/render/bar.rs`, `src/server/core.rs` | read: `src/server/render.rs:29-98`, `src/server/render/bar.rs:204-222`, `src/server/core.rs:498-541`
  - contract: `Bar.zoomed: bool`, set from `is_zoomed()`; `Scene::from` takes `visible()`; update the `Scene.panes` doc comment
  - contract: `right()` puts `badge("ZOOM")` and a gap before the Normal, Repeat and Scroll text; Prefix is unchanged
  - also: add `zoomed: false` to the `Bar` literals in tests at `render/compose.rs:467` and `render/painter.rs:474`
  - done: `cargo test --lib server::render`
- [ ] 4. Add `Command::Zoom` and resize through it (after: 1, 3)
  - edit: `src/server/core/bindings.rs`, `src/server/core.rs` | read: `src/server/core/bindings.rs:12-112`, `src/server/core/bindings.rs:258-275`, `src/server/core/bindings.rs:440-475`, `src/server/core.rs:211-300`, `src/server/core.rs:470-477`
  - contract: `NAMES` (now 21) `"zoom"`, `HELP` Panes `"zoom"`, `HINTS` (now 9) `"zoom"` after `focus`, default `'z'`, not in `repeats`
  - contract: `Zoom` and all four `Focus*` commands run inside `State::resize`; `placement` uses `visible()`
  - contract: update `hints_name_the_first_key_of_each_command` (`bindings.rs:628`)
  - tests: `\x02z` emits one `Resize` to the view and a scene of one pane; `z` again restores it; `\x02h` from a zoom resizes only the zoomed pane; one pane emits nothing; a click while zoomed keeps the focus
  - done: `cargo test --lib server::core`
- [ ] 5. Test zoom through the real binary (after: 4)
  - edit: `tests/session.rs` | read: `tests/session.rs:511-527`
  - contract: split, `\x02z`, `stty size` says `23 80`, the left pane's text is gone and `ZOOM` shows; `\x02z` brings the text back
  - done: `cargo test --test session zoom`

## Fresh session
- [ ] 6. Write `docs/decisions/0028-pane-zoom.md` from `git diff` + `PLAN.md`, and update the docs
  - edit: `docs/decisions/0028-pane-zoom.md` (new), `docs/decisions/0024-split-tree.md`, `docs/architecture.md`, `CLAUDE.md`
  - contract: architecture gains the `z` key, the `zoom` command and zoom in the layout model; the "focusing none" rule names the exception
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

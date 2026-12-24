# Tasks: stacked panes
Status: not started

- [ ] 1. Let a column hold a stack, with no change in behaviour yet
  - edit: `src/layout.rs`, `src/server/core.rs`, `src/server/render/compose.rs` (test literals) | read: `src/layout.rs:14-238`, `src/server/core.rs:140-149`
  - contract: `Column { panes: Vec<PaneId>, focus: usize, width: Width }`, never empty; `Placement.y: i32`; rename `columns()` to `panes()`, one placement per pane; `separators()` still yields one per column gap
  - done: `cargo test --lib`
- [ ] 2. Add stack operations and heights (after: 1)
  - edit: `src/layout.rs` | read: `src/layout.rs:55-116`
  - contract: `open_below(&mut self, PaneId) -> bool`, false if empty, duplicate or no room; `focus_up`/`focus_down(&mut self) -> bool`; `close` and `focus` work inside stacks; `visible()` also filters by `y`
  - contract: `dividers(&self) -> impl Iterator<Item = Divider>`, `Divider { x: i32, y: u16, cols: u16 }`, only those in view
  - done: `cargo test --lib layout::`
- [ ] 3. Extend the exhaustive layout test (after: 2)
  - edit: `src/layout.rs` | read: `src/layout.rs:419-519`
  - contract: add `OpenBelow`, `FocusUp`, `FocusDown` and a view height to `SetView`; check that the focused pane is in view, stacks fill the height when they fit, and other columns keep their size
  - done: `cargo test --lib layout::tests::invariants`

--- session cut: layout -> server ---

- [ ] 4. Draw stacks and dividers (after: 2)
  - edit: `src/server/render.rs`, `src/server/render/compose.rs` | read: `src/server/render/compose.rs:34-108`, `src/server/render.rs:19-38,90-159`
  - contract: `Scene.dividers: Vec<Divider>`; `draw_pane` offsets cells and cursor by `y` and clips rows; green rules as above; add a stack to `round_trip`
  - done: `cargo test --lib server::render::`
- [ ] 5. Bind the keys and emit the effects (after: 2)
  - edit: `src/server/core.rs`, `src/server/core/keys.rs` | read: `src/server/core.rs:73-137,432-449`, `src/server/core/keys.rs:9-25,114-129,177-230`
  - contract: `Command::{OpenBelow, FocusUp, FocusDown}`; only the focus commands repeat; opening emits `Spawn` plus `Resize` for stack mates, and closing or `PaneExited` resizes the survivors
  - contract: `ESC[A`/`ESC[B` and `ESCOA`/`ESCOB` are now bound, so move `ESC[A` out of `unbound_keys_are_swallowed_whole`; add `\x02v` and `\x02k` to the exhaustive test
  - done: `cargo test --lib server::core::`
- [ ] 6. Test a stack through real panes (after: 4, 5)
  - edit: `src/server/runtime.rs` (tests) | read: `src/server/runtime.rs:374-401`
  - contract: `\x02v` shows a second "ready"; after `\x02k`, typed text reaches the upper pane; `\x02x` leaves the other pane running
  - done: `cargo test --lib server::runtime::`, then the full verify command from `CLAUDE.md`

## Fresh session
- [ ] 7. Write `docs/decisions/0012-stacked-panes.md` from the diff and this plan, and update `docs/architecture.md` and the status in `CLAUDE.md`
  - done: they record what shipped and any deviations from this plan

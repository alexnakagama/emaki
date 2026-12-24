# Tasks: server core
Status: not started

- [ ] 1. Split input into keys and commands
  - edit: `src/server/core/keys.rs` (new), `src/server/core.rs` (new), `src/server.rs`
  - contract: `enum Command { Open, Close, FocusLeft, FocusRight, CycleWidth, Shrink, Grow, Detach }`; `enum Action { Send(Vec<u8>), Run(Command) }`; `Keys::feed(&mut self, &[u8]) -> Vec<Action>`
  - contract: arrows match as `ESC [ C` and `ESC O C`; adjacent `Send` bytes are merged; order is kept
  - done: `cargo test --lib server::core::keys`
- [ ] 2. Add state, pane lifecycle and drawing
  - edit: `src/server/core.rs` | read: `src/layout.rs:43-116`, `src/server/render.rs:14-34`
  - contract: `State::new(Size) -> (State, Vec<Effect>)` opens the first pane; `update(&mut State, Event) -> Vec<Effect>`
  - contract: `enum Event { Input(Vec<u8>), Resize(Size), PaneExited(PaneId) }`
  - contract: `enum Effect { Spawn { pane: PaneId, size: Size }, Write { pane: PaneId, bytes: Vec<u8> }, Resize { pane: PaneId, size: Size }, Close(PaneId), Draw(Scene), Detach, Exit }`
  - contract: at most one `Draw`, last, only if the scene changed; none with `Exit`; unknown pane gives no effects
  - done: `cargo test --lib server::core::tests::lifecycle`
- [ ] 3. Run commands and resize panes
  - edit: `src/server/core.rs` | read: `src/layout.rs:100-195`
  - contract: `Ctrl-b l foo` in one read sends ` foo` to the newly focused pane; opening, closing or focusing emits no `Resize`
  - done: `cargo test --lib server::core::tests::commands`
- [ ] 4. Test every short event sequence
  - edit: `src/server/core.rs` | read: `explore` in `src/layout.rs` tests
  - contract: replaying the effects gives the same panes and sizes as the workspace; the last `Draw` equals `Scene::from`
  - done: `cargo test --lib server::core::tests::effects_match`

## Fresh session
- [ ] 5. Write `docs/decisions/0009-core-behaviour.md`, update `docs/architecture.md`, archive the plan as `docs/plans/archive/core.md`, then run the full verify command from `CLAUDE.md`

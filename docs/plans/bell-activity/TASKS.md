# Tasks: bells and activity marks
Status: not started

- [ ] 1. Latch bells and add one-shot activity in `term`
  - edit: `src/term.rs`, `src/term/listener.rs`, `src/term/pane.rs`; one no-op arm in `src/server/runtime.rs:271` | read: `src/term/listener.rs:17-90`, `src/term/pane.rs:18-66,129-159`
  - contract: `PaneEvent::Activity`; `Listener` gains `rung` and `watched: Arc<AtomicBool>`, both false at first
  - contract: `Bell` is sent only if `rung` was clear; `Wakeup` also sends `Activity` if `watched` was set, clearing it, whatever `dirty` is
  - contract: `PaneInput::heard(&self)` clears `rung`; `PaneInput::watch(&self)` sets `watched`; neither locks
  - done: `cargo test --lib term::listener`
- [ ] 2. Yield workspaces one by one
  - edit: `src/layout/workspaces.rs` | read: `src/layout/workspaces.rs:27-73`
  - contract: `Workspaces::iter(&self) -> impl Iterator<Item = &Workspace>` — top to bottom, trailing empty one included
  - done: `cargo test --lib layout::workspaces`

--- session cut: term, layout -> render ---

- [ ] 3. Put marks in the bar's data
  - edit: `src/server/render.rs`, `src/server/render/bar.rs`, `src/server/core.rs`; test literals in `compose.rs:467`, `painter.rs:474` | read: `src/server/render.rs:49-75`, `src/server/core.rs:518-545`
  - contract: `pub enum Mark { Activity, Bell }` deriving `Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord`, in `render.rs`
  - contract: `Bar.workspaces: Vec<Option<Mark>>` (was `usize`), `BarPane.mark: Option<Mark>`; core fills in `None` for now
  - done: `cargo test --lib server::`
- [ ] 4. Draw the marks, with the `alert` colour (after: 3)
  - edit: `src/server/render/bar.rs`, `src/server/render/theme.rs`, `src/config.rs` | read: `src/server/render/bar.rs:97-190`, `src/config.rs:143-205,400-424`
  - contract: `Theme.alert: Color`, default `Indexed(3)`; key `theme.alert`
  - contract: labels ` 2! ` and ` 2! nvim `, `*` for activity; an active item stays a badge but keeps its mark
  - done: `cargo test --lib server::render::bar && cargo test --lib config`
- [ ] 5. Ring the host's bell from the render thread
  - edit: `src/server/render/worker.rs` | read: `src/server/render/worker.rs:35-175,364-405`
  - contract: `RenderMsg::Bell` sets `rung: bool`, handled like `copied`: ignored without a client, cleared on attach, `\x07` after the painted bytes
  - done: `cargo test --lib server::render::worker` — sent once, waits for the ack, several make one, dropped without a client

--- session cut: render -> core ---

- [ ] 6. Keep marks in the core and wire the runtime (after: 1-5)
  - edit: `src/server/core.rs`, `src/server/runtime.rs`, `src/config.rs` | read: `src/server/core.rs:19-72,118-150,280-290,500-550,646-680`, `src/server/runtime.rs:19-28,190-290`
  - contract: `Settings.bell`, `Settings.activity`: `bool`, default true, from top-level config keys; the core tests' `settings()` sets `activity: false`
  - contract: `Event::PaneBell(PaneId)`, `Event::PaneActivity(PaneId)`; `Effect::Bell`, `Effect::Watch(PaneId)`
  - contract: `State.marks: HashMap<PaneId, Mark>`, `State.hidden: HashSet<PaneId>`; `close` forgets both; events for unknown panes are ignored
  - contract: before `draw`, `State::settle` clears marks by the rules in `PLAN.md`, then emits `Watch` for each pane newly out of sight if `activity`; `Draw` stays last
  - contract: `CoreMsg::PaneBell` calls `heard()` and then applies the event; `Effect::Watch` calls `watch()`; `Effect::Bell` sends `RenderMsg::Bell`
  - done: `cargo test --lib server:: && cargo test --lib config` — bell beats activity, zoom hides, a move keeps marks, leaving again re-arms
- [ ] 7. Test through a real session (after: 6)
  - edit: `tests/session.rs` | read: `tests/session.rs:130-180,528-547`
  - contract: a delayed `printf '\a'` in workspace 1 shows `1!` from workspace 2 and goes on return; delayed `echo` shows `1*`
  - done: `cargo test --test session`

## Fresh session
- [ ] 8. Write `docs/decisions/0029-bell-and-activity.md` from `git diff` + `PLAN.md`; update `docs/architecture.md` (config, pane events, core, rendering) and the status line of ADR 0020
  - done: records shipped behaviour and deviations from `PLAN.md`
- [ ] 9. Run verify, then move `PLAN.md` to `docs/plans/archive/bell-activity.md` with a `Status: done` line and delete this file
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

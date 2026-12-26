# Tasks: focus events
Status: not started

- [ ] 1. Let a pane be told of its focus
  - edit: `src/term/listener.rs`, `src/term/screen.rs`, `src/term/pane.rs` | read: `src/term/listener.rs:89-136`, `src/term/screen.rs:294-304`, `src/term/pane.rs:20-112,171-181,292-314`
  - contract: `Listener::focus_events(&self) -> Arc<AtomicBool>`, stored by `snapshot` next to `bracketed`
  - contract: `PaneInput::focus(&mut self, focused: bool)` — writes `ESC [ I`/`ESC [ O` if the flag is set; during a marked paste keeps only the latest, sent after `Paste::End`
  - tests: `focus_is_told_to_a_program_that_asked`, `focus_waits_for_the_end_of_a_paste`, and nothing sent without the mode
  - done: `cargo test --lib term::pane`

--- session cut: term -> server ---

- [ ] 2. Work out focus changes in the core
  - edit: `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core.rs:60-161,392-408,533-539,670-765`, `src/server/runtime.rs:411-446`
  - contract: `Event::HostFocus(bool)`; `Effect::Focus { pane: PaneId, focused: bool }`; `State` gains `host_focused: bool` (starts false, so existing effect lists hold) and `told_focus: Option<PaneId>`
  - contract: `State::tell_focus(&mut self, effects: &mut Vec<Effect>)` — old pane's `false`, then new pane's `true`; skips an old pane that is gone
  - call it: end of `State::focus` (a click's report follows), after each action beside `drop_lost_grab`, and before `settle`
  - runtime: `Effect::Focus` arm in `carry_out` calls `PaneInput::focus`
  - tests (`mod focus`): focus move then a key in one read, workspace switch, empty workspace, focused pane closed, host focus lost and regained, no repeats
  - done: `cargo test --lib server::core::tests`
- [ ] 3. Read focus reports from a client's input
  - edit: `src/server/host.rs` | read: `src/server/host.rs:43-81,180-215`
  - contract: `pub fn take_focus(input: Vec<u8>) -> (Vec<u8>, Option<bool>)` — removes every report; last one wins; `ESC [` at the end passes
  - done: `cargo test --lib server::host`
- [ ] 4. Track each client's focus in the runtime (after: 2, 3)
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:187-300,357-378,882-901,940-955`
  - contract: `replies: HashMap<ClientId, Replies>` becomes `hosts: HashMap<ClientId, Host>`, `struct Host { replies: Replies, focused: bool }` with `focused` true at `join`; `Core` gains `focused: bool`, starting false
  - contract: `Core::fit_focus(&mut self) -> Result<(), Stop>` — applies `Event::HostFocus` if "any host focused" changed
  - call it: in `handle` after `join`, between `hear` and `input`, and after `release` for `Input` and `Detach`; `hear` runs `take_focus` on what `Replies::take` returns
  - tests: a report is not typed and does not activate its client; two clients, one losing focus sends nothing; detaching then attaching shows `^[[O^[[I` through `cat -v`
  - done: `cargo test --lib server::runtime`

--- session cut: server -> host terminal ---

- [ ] 5. Ask host terminals for focus reports (after: 4)
  - edit: `src/server/render/diff.rs`, `src/client/terminal.rs`, `tests/session.rs` | read: `src/server/render/diff.rs:19-58,252-260`, `src/client/terminal.rs:15-20`, `tests/session.rs:341-394`
  - contract: `write_modes` sends `\x1b[?1004h` after `BRACKETED_PASTE` when `prev` is `None`; `LEAVE` gains `\x1b[?1004l` next to `\x1b[?2004l`
  - tests: exact string at `diff.rs:257`; both `marked` in `tests/session.rs` gain `focus_events: true`; new session test types `\x1b[O` and `\x1b[I` at `cat -v` with the mode set
  - done: `cargo test --lib render::diff && cargo test --lib client::terminal && cargo test --test session`

## Fresh session
- [ ] 6. Write `docs/decisions/0036-focus-events.md` from `git diff` + `PLAN.md`; update `docs/architecture.md:151-240` (pane input, core events and effects, runtime, frame modes) and the pointer at `docs/decisions/0018-host-modes.md:45-46`
  - done: records shipped behaviour, the stale-mode limit and deviations from `PLAN.md`

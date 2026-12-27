# Tasks: Keep finished panes
Status: not started

- [ ] 1. Parse `keep` in a program key's table
  - edit: `src/server/core/bindings.rs`, `src/config.rs`; add `keep: false` to the literals at `src/server/runtime.rs:963`, `src/server/core.rs:1345`, `src/server/core/keys.rs:1179`, `bindings.rs:911` | read: `bindings.rs:379-386`, `config.rs:227-274`, `config.rs:426-452`
  - contract: `Program { open: Command, argv: Vec<String>, keep: bool }`; entries in any order, exactly one opener, a repeated or lone `keep` is an error
  - done: `cargo test --lib config::tests`
- [ ] 2. Keep an ended pane in the core
  - edit: `src/server/core.rs`; bind the new field at `src/server/runtime.rs:601` so it compiles | read: `core.rs:62-143`, `core.rs:263-291`, `core.rs:410-421`, `core.rs:788-847`, `core.rs:913-1023`
  - contract: `Effect::Spawn { .., keep: bool }`, set by `launch`, false from `open`
  - contract: `Event::PaneEnded(PaneId, Option<ExitStatus>)`; ignored for a pane already closed
  - contract: `State.ended: HashMap<PaneId, String>` holds the status text, removed in `close`; `PaneEnded` also removes the pane's `mouse` entry
  - contract: if the pane is focused, notice `<status>; Enter closes the pane`; else `Mark::Activity` as in `PaneActivity`
  - contract: for a focused ended pane, `Action::Send(b"\r")` runs `Command::Close`, other `Send` and `Paste` do nothing, and `scene.legacy_keys` is true
  - contract: bar name is `<status>: <name or title>`, or `<status>` with neither
  - done: `cargo test --lib server::core::tests`
- [ ] 3. Report a kept pane's end from the runtime
  - edit: `src/server/runtime.rs` | read: `runtime.rs:25-35`, `runtime.rs:314-318`, `runtime.rs:597-613`, `runtime.rs:656-704`, `runtime.rs:739-743`, tests `runtime.rs:904-980`
  - contract: `spawn(.., cwd: Option<PathBuf>, keep: bool)`; `PaneEvent::Exited(status)` sends `CoreMsg::PaneEnded(pane, status)` if `keep`, else `PaneExited(pane)`
  - contract: a failed spawn always sends `PaneExited`, kept or not
  - contract: `PaneEnded` applies the event, then removes `self.panes[pane]` without `RenderMsg::Close`
  - contract: `kept_dirs: HashMap<PaneId, PathBuf>`, filled on a kept spawn from `options.cwd`, the fallback in `from_cwd`, removed in `close`
  - tests: output and status stay after exit; Enter closes; a pane opened from it starts in its directory; a kept `/nonexistent` closes
  - done: `cargo test --lib server::runtime::tests`

--- session cut: server -> protocol and CLI ---

- [ ] 4. Carry `keep` in `Launch`
  - edit: `src/protocol.rs`, `src/server/runtime.rs`; `keep: false` at `src/main.rs:93` until task 5 | read: `protocol.rs:14-31`, `protocol.rs:235-279`, `protocol.rs:330-343`, tests from `protocol.rs:417`, `runtime.rs:554-590`, `runtime.rs:904-909`
  - contract: `Launch { argv, cwd, keep: bool }`; `VERSION = 6`; parts are command, cwd, `0`/`1` as one byte, argv; any other flag is refused
  - contract: `Core::command` passes `launch.keep` to `spawn`, false without a program
  - done: `cargo test --lib protocol::tests && cargo test --lib server::runtime::tests`
- [ ] 5. Add `emaki run --keep`
  - edit: `src/main.rs`, `tests/session.rs` | read: `main.rs:13-15`, `main.rs:38-51`, `main.rs:86-104`, `tests/session.rs:341-363`, `tests/session.rs:631-652`
  - contract: `emaki run [--keep] <session> <command> [-- <program> [<arg>...]]`; `--keep` without a program exits 2
  - tests: `a_kept_program_stays_until_enter` via the CLI and via a `keep = true` key: output and `exited 3` show, Enter removes them, the shell still answers
  - done: `cargo test --test session a_kept_program_stays_until_enter && cargo test --test session a_session_is_controlled_from_outside`

## Fresh session
- [ ] 6. Write `docs/decisions/0046-keep-panes.md` from `git diff` + `PLAN.md`; update `docs/architecture.md:39` (CLI), `:98-148` (config), `:191` (pane events) and the core events; point 0044 and 0045 to 0046
  - done: records shipped behaviour and deviations from `PLAN.md`; the verify command in `CLAUDE.md` passes

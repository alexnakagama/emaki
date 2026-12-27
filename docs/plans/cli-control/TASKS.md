# Tasks: CLI control
Status: not started

- [ ] 1. Add the request and its reply to the protocol
  - edit: `src/protocol.rs`, `src/server/socket.rs` | read: `src/protocol.rs:10-212`, `src/server/socket.rs:113-130`
  - contract: `pub struct Launch { pub argv: Vec<String>, pub cwd: PathBuf }`
  - contract: `ClientMsg::Run { command: String, launch: Option<Launch> }` tag 6; `ServerMsg::Ran(Result<(), String>)` tag 4; `VERSION = 5`
  - contract: `Run` payload is parts of `u32` LE length + bytes: command, then with a launch cwd (raw bytes) and each argument. Two parts, a cut part or bad UTF-8 are `InvalidData`
  - contract: `Ran` payload is byte 0, or byte 1 + the error's UTF-8
  - contract: `socket::read` returns on `Run`, as on `Hello`
  - test: extend both round trips; add `a_malformed_run_is_refused`
  - done: `cargo test --lib protocol::tests`
- [ ] 2. Let the core run a command that was not typed
  - edit: `src/server/core.rs`, `src/server/core/bindings.rs` | read: `src/server/core.rs:257-324`, `src/server/core.rs:859-925`, `src/server/core/bindings.rs:310-335`
  - contract: `Event::Run(Command)` — calls `State::run`; if the focused pane changed, `keys.focus_lost()` as in `PaneExited`
  - contract: `Command::scriptable(self) -> bool` — false for Detach, Reload, Help, RenamePane, RenameWorkspace, Scroll(_)
  - contract: `Command::opens(self) -> bool` — Open, OpenRight, OpenBelow
  - test: in `mod commands` (`src/server/core.rs:1178`): same effects as the key; ends scroll mode when the focus moves
  - done: `cargo test --lib server::core`
- [ ] 3. Run requests on the core thread and answer them (after: 1, 2)
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:19-79`, `src/server/runtime.rs:265-314`, `src/server/runtime.rs:522-602`
  - contract: `CoreMsg::Run(String, Option<Launch>, Sender<Result<(), String>>)`
  - contract: `pub fn run(&self, command: String, launch: Option<Launch>) -> Result<(), String>` on `Server` — blocks; a dropped reply is "the session has ended"
  - contract: `Core::run` checks in order: parse, `scriptable`, launch without `opens`, `state.mid_input()`; then `update(Event::Run)`, carrying out effects in order
  - contract: `fn spawn(&mut self, pane, size, from, launch: Option<Launch>) -> Result<io::Result<()>, Stop>` — a launch overrides command and cwd; an error still queues `PaneExited`; `carry_out` ignores the inner result
  - contract: errors: "`x` can't be run from outside", "`x` takes no program", "a paste is under way; try again", "no room for another pane", "could not start `prog`: …"
  - contract: `Err(Stop)` from an effect replies `Ok` first, then stops
  - test: launch shows output in its cwd; missing program and no room are errors and the session goes on; closing the last pane is `Ok`
  - done: `cargo test --lib server::runtime`
- [ ] 4. Answer `Run` in place of `Hello`
  - edit: `src/server/socket.rs` | read: `src/server/socket.rs:75-111`, `src/server/socket.rs:176-200`, `src/server/socket.rs:324-335`
  - contract: `connect` writes `ServerMsg::Ran(server.run(command, launch))` and returns, attaching nothing
  - test: `run_in_place_of_hello_is_answered` — an attached client stays attached
  - done: `cargo test --lib server::socket`

--- session cut: server -> client ---

- [ ] 5. Send a command from the client library (after: 1)
  - edit: `src/client/control.rs` | read: `src/client/control.rs:12-49`, `src/client/control.rs:101-136`
  - contract: `pub fn run(dir: &Path, name: &Name, command: String, launch: Option<Launch>) -> io::Result<()>`
  - contract: share `kill`'s connecting and "no session named X"; set a `TIMEOUT` read timeout after `check_version`, which clears its own
  - contract: `Ran(Err(e))` is `io::Error::other(e)`; any other message or an end is "the server did not answer"
  - done: `cargo test --lib client::control`
- [ ] 6. Add `emaki run` (after: 4, 5)
  - edit: `src/main.rs`, `src/protocol/name.rs`, `tests/session.rs` | read: `src/main.rs:15-75`, `src/protocol/name.rs:9-10`, `tests/session.rs:62-68`, `tests/session.rs:319-339`
  - contract: arms before `[Some(name)]`: `run <session> <command>`, `run <session> <command> -- <program> [args…]`; any other `run …` is `usage()`
  - contract: `RESERVED` gains `"run"`; `USAGE` gains `emaki run <session> <command> [-- <program> [<arg>...]]`
  - contract: `cwd` is `std::env::current_dir()`, read only with a program
  - test: `a_session_is_controlled_from_outside` — program's output reaches the attached host; exit codes 0, 1 (unknown command, no session), 2 (nothing after `--`); add `run` to `invalid_names_are_refused`
  - done: `cargo test --test session a_session_is_controlled_from_outside && cargo test --lib protocol::name`

## Fresh session
- [ ] 7. Write `docs/decisions/0044-cli-control.md` from `git diff` + `PLAN.md`; update `docs/architecture.md`
  - edit: `docs/decisions/0044-cli-control.md` (new), `docs/architecture.md` | read: `docs/architecture.md:26-38`, `docs/decisions/0026-named-sessions.md`
  - done: records shipped behavior and deviations from `PLAN.md`; `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` passes

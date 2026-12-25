# Tasks: Named sessions
Status: not started

- [ ] 1. Add the session name type
  - edit: `src/protocol/name.rs` (new), `src/protocol.rs` | read: `src/protocol.rs:1-17`
  - contract: `pub struct Name(String)` (Debug, Clone, PartialEq, Eq, PartialOrd, Ord); `FromStr<Err = String>`, `Display`, `Default` = `main`, `as_str(&self) -> &str`, `is_default(&self) -> bool` — rules in PLAN.md
  - done: `cargo test --lib protocol::name`
- [ ] 2. Give each session a directory
  - edit: `src/protocol/dir.rs` | read: `src/protocol/dir.rs:1-58`
  - contract: `pub fn session_dir(name: &Name) -> io::Result<PathBuf>` — `runtime_dir()?.join(name)`, passed through `secure`
  - contract: `pub fn sessions(dir: &Path) -> io::Result<Vec<Name>>` — sorted; skips non-directories, symlinks and invalid names; doesn't check liveness
  - done: `cargo test --lib protocol::dir`
- [ ] 3. Let a client end the session
  - edit: `src/protocol.rs`, `src/server/runtime.rs`, `src/server/socket.rs` | read: `src/protocol.rs:10-82`, `src/server/runtime.rs:30-73`, `src/server/socket.rs:75-118`
  - contract: `ClientMsg::Kill` (tag 4, empty payload); `VERSION = 2`; `Server::end(&self)` sends `CoreMsg::Shutdown`
  - contract: `socket::connect` on first message `Kill` calls `end` without attaching; `read` returns on a later `Kill`; an attached client gets `Exited`
  - done: `cargo test --lib protocol && cargo test --lib server::socket`

--- session cut: protocol, server -> client, CLI ---

- [ ] 4. Attach to and serve a session by name
  - edit: `src/client/connect.rs`, `src/client.rs`, `src/main.rs` | read: `src/client/connect.rs:22-44`, `src/client.rs:37-49`, `src/main.rs:10-69`
  - contract: `connect(dir: &Path, name: &Name, size: Size)`, `client::run(dir: &Path, name: &Name)`; `dir` is the session's; hidden arguments become `server <name> <cols> <rows>`
  - contract: `[]` -> `Name::default()`, `[name]` -> parsed; an invalid name prints its error and exits 2; end messages as in PLAN.md
  - done: `cargo test --lib client && cargo build`
- [ ] 5. Move the integration tests to session directories
  - edit: `tests/session.rs` | read: `tests/session.rs:14-110`, `tests/session.rs:229-250`
  - contract: `Runtime::socket(&self, name: &str)` = `<dir>/emaki/<name>/socket`; `attach()` unchanged, plus `attach_to(name)`; `Drop` sends `Kill` to every live session
  - contract: new test `named_sessions_are_independent` — ending `work` leaves `main` running
  - done: `cargo test --test session`
- [ ] 6. Add `ls` and `kill`
  - edit: `src/client/control.rs` (new), `src/client.rs`, `src/main.rs` | read: `src/client.rs:93-119`, `src/client/connect.rs:46-80`
  - contract: `pub fn list(dir: &Path) -> io::Result<Vec<Name>>` and `pub fn kill(dir: &Path, name: &Name) -> io::Result<()>`; `dir` is `runtime_dir()`
  - contract: `kill` checks the server's version, sends `Kill`, polls until connecting fails, 5 s limit; not running -> `no session named <name>`
  - contract: `USAGE = "usage: emaki [<session> | ls | kill <session> | --version]"`
  - done: `cargo test --lib client::control`
- [ ] 7. Test `ls` and `kill` against the binary
  - edit: `tests/session.rs` | read: `tests/session.rs:59-96`
  - contract: test `sessions_are_listed_and_killed` — `ls` shows both, `kill work` ends its client with `[exited: work]`, `ls` then shows `main`; killing it again fails
  - done: `cargo test --test session sessions_are_listed`

--- session cut: CLI -> bar ---

- [ ] 8. Pass the name to the session's settings
  - edit: `src/server/core.rs`, `src/config.rs`, `src/main.rs` | read: `src/server/core.rs:18-42`, `src/config.rs:118-127`, `src/config.rs:332-341`, `src/main.rs:41-59`
  - contract: `Settings.session: Option<String>`, default `None`; not a config key; `serve` sets it unless `is_default()`
  - done: `cargo test --lib config && cargo check --all-targets`
- [ ] 9. Show the name at the left of the bar
  - edit: `src/server/render.rs`, `src/server/render/bar.rs`, `src/server/core.rs`, `src/server/render/compose.rs` (fixture line only) | read: `src/server/render/bar.rs:13-91`, `src/server/render/bar.rs:134-185`, `src/server/render.rs:47-61`, `src/server/core.rs:157-180`, `src/server/core.rs:498-518`, `src/server/render/compose.rs:450-457`
  - contract: `Bar.session: Option<String>`, kept in `State`; drawn before the workspaces, followed by `DIVIDER`; hidden during prefix hints
  - contract: `LEFT` gains a last, barest level without the name; `None` draws exactly what it does today
  - done: `cargo test --lib server::render && cargo test --lib server::core`

## Fresh session
- [ ] 10. Write `docs/decisions/0026-named-sessions.md` from `git diff` + `PLAN.md`
  - edit: also `docs/architecture.md`, `docs/decisions/0011-client-and-socket.md` (link to 0026) and the status line in `CLAUDE.md:6` | read: `docs/architecture.md:1-30`, `docs/decisions/0011-client-and-socket.md:13-52`
  - done: records shipped behavior and deviations from `PLAN.md`; full verify from `CLAUDE.md` passes

# Tasks: Configuration
Status: not started

Line ranges are those of commit befb427; earlier tasks shift them.

- [ ] 1. Add the key and binding types, moving `Command` and `repeats` out of `keys.rs`
  - edit: `src/server/core/bindings.rs` (new), `src/server/core/keys.rs`, `src/server/core.rs` | read: `src/server/core/keys.rs:1-46`, `:156-184`
  - contract: `pub enum Key { Char(char), Up, Down, Left, Right, PageUp, PageDown }` (`Ord`); control keys are `Char('\x01')` etc.
  - contract: `Key::read(input: &[u8]) -> Option<(Key, usize)>` — arrows as `ESC [` and `ESC O`; lone `ESC`, invalid UTF-8: `None`
  - contract: `impl FromStr for Key` and `for Command`, `Err = String` naming the bad text; key spellings as in `PLAN.md`
  - contract: command names: `open open-below close focus-{left,right,up,down} workspace-{up,down} workspace-1`..`workspace-9` `move-column-{up,down} cycle-width shrink grow detach scroll scroll-page-up`
  - contract: `Bindings::new(prefix: Key, changes: impl IntoIterator<Item = (Key, Option<Command>)>) -> Result<Bindings, String>` — merges over defaults; errs on bad prefix or prefix also bound
  - contract: `Bindings::prefix(&self) -> u8`, `Bindings::get(&self, Key) -> Option<Command>`; `Default` is today's keys; `core.rs` has `pub use bindings::{Bindings, Command, Key}`
  - done: `cargo test server::core::bindings`
- [ ] 2. Make `Keys` use `Bindings`, removing `PREFIX` and `binding`
  - edit: `src/server/core/keys.rs` | read: `src/server/core/keys.rs:65-184`
  - contract: `Keys::new(bindings: Bindings) -> Keys`; `Default` kept, so the existing tests pass unchanged
  - contract: a doubled prefix sends the configured byte; `scroll_binding` unchanged; test a changed prefix, a rebound key and an unbound one
  - done: `cargo test server::core::keys`
- [ ] 3. Give `State` its settings, removing `WIDTH_STEP` and the fixed `Width::Half`
  - edit: `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core.rs:48-135`, `src/server/runtime.rs:139-155`, `:525-540`
  - contract: `pub struct Settings { pub bindings: Bindings, pub column_width: Width, pub resize_step: u8 }`; `Default` is `Half` and 5
  - contract: `State::new(size: Size, settings: Settings)` — 13 test sites and 2 in `runtime.rs` pass `Settings::default()`
  - done: `cargo test server::core`
- [ ] 4. Pass the settings through `runtime::start`
  - edit: `src/server/runtime.rs`, `src/server/daemon.rs`, `src/server/socket.rs` | read: `src/server/runtime.rs:139-168`, `src/server/daemon.rs:16-43`, `src/server/socket.rs:145-155`
  - contract: `start(options: PaneOptions, settings: Settings, size: Size) -> io::Result<Server>`; `daemon::run` passes the default until task 6
  - done: `cargo test server::`

--- session cut: server -> config ---

- [ ] 5. Add the config module
  - edit: `Cargo.toml`, `src/lib.rs`, `src/config.rs` (new) | read: `src/protocol/dir.rs:15-36`, `src/term.rs:38-50`, `src/layout/width.rs:1-9`
  - contract: `pub struct Config { pub settings: Settings, pub scrollback: usize, pub shell: Option<(String, Vec<String>)> }`; `Default` has scrollback 10,000 and no shell
  - contract: `pub fn load() -> io::Result<Config>` — missing file is the default; errors start with the file's path
  - contract: `fn parse(text: &str) -> Result<Config, String>`; `fn location(config: Option<OsString>, home: Option<OsString>) -> Option<PathBuf>`
  - contract: serde newtypes over `FromStr` for keys and commands; test that a bad key, command and field each report their line
  - contract: `shell` non-empty; its program an absolute path or a name on `PATH`, and an existing file; test `load`'s check with `PATH` passed in
  - done: `cargo test config::`
- [ ] 6. Load it when starting a server, removing `SCROLLBACK` from `main.rs`
  - edit: `src/main.rs`, `src/server/daemon.rs`, `src/client/connect.rs` | read: `src/main.rs:43-57`, `src/server/daemon.rs:16-43`, `:85-122`, `src/client/connect.rs:23-42`
  - contract: `daemon::run(dir: &Path, options: PaneOptions, settings: Settings, size: Size) -> io::Result<()>`; `start_server` calls `config::load()?` before opening the log
  - done: `cargo test server::daemon && cargo test client::connect`
- [ ] 7. Test it through the real binary
  - edit: `tests/session.rs` | read: `tests/session.rs:20-65`, `:129-152`
  - contract: `attach` sets `XDG_CONFIG_HOME` to `""`; configs go in `.config/emaki/config.toml` under the test's `HOME`
  - contract: a changed prefix detaches; a bad file prints its path and leaves no socket; a file broken after start still lets a client reattach
  - done: `cargo test --test session`

## Fresh session
- [ ] 8. Write `docs/decisions/0015-configuration.md` from `git diff` + `PLAN.md`; update `docs/architecture.md` (intro, Keys, a Config section with an example file, milestone 4, the scrollback question) and the status in `CLAUDE.md`
  - done: records shipped behaviour and deviations from `PLAN.md`; the verify command in `CLAUDE.md` passes

# Tasks: Program keys
Status: not started

- [ ] 1. Hold programs in `Bindings`
  - edit: `src/server/core/bindings.rs`, `src/server/core.rs` (export at :12) | read: `src/server/core/bindings.rs:310-410`, `:763-797`
  - contract: `pub struct Program { pub open: Command, pub argv: Vec<String> }` (Debug, Clone, PartialEq, Eq); `Bindings::with_programs(self, impl IntoIterator<Item = (Key, Program)>) -> Result<Bindings, String>` — takes each key out of `keys`, refuses the prefix with the error `new` gives; `program(&self, Key) -> Option<&Program>`; `new` and `get` unchanged
  - done: `cargo test --lib server::core::bindings`
- [ ] 2. List program keys in the help
  - edit: `src/server/core/bindings.rs`, `src/server/render/help.rs`, `src/server/render/compose.rs` | read: `src/server/core/bindings.rs:412-455`, `:658-704`, `src/server/render/help.rs:17-30`, `:90-100`, `src/server/render/compose.rs:498-506`
  - contract: `HelpLine::Keys { keys: String, what: Cow<'static, str> }`; each program is a line after those of "Panes", `what` = argv joined by spaces, control characters as spaces, cut to 40 characters ending in `…`; "Panes" keeps its heading if only programs are left
  - done: `cargo test --lib help`
- [ ] 3. Read programs from `[keys]`
  - edit: `src/config.rs` | read: `src/config.rs:114-145`, `:219-232`, `:273-285`, `:339-383`, `:457-487`
  - contract: `Binding` is `Unbound`, `Command(Command)` or `Program(Program)`, read by a visitor (`visit_str`, `visit_map`); refused with the line: a command that does not open (`` `zoom` takes no program ``), an empty array or program name, a table without exactly one entry; no `PATH` check
  - done: `cargo test --lib config::`

--- session cut: settings -> core and runtime ---

- [ ] 4. Open the program from its key (after: 1)
  - edit: `src/server/core/keys.rs`, `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core/keys.rs:22-31`, `:252-277`, `:440-458`, `src/server/core.rs:93-99`, `:258-275`, `:900-906`, `src/server/runtime.rs:551-600`, `:644-690`
  - contract: `Action::Launch(Program)`, pushed in `Mode::Prefix` only, then `Mode::Normal`; `Effect::Spawn { pane, size, from, program: Option<Vec<String>> }`; runtime `spawn(.., from, program: Option<Vec<String>>, cwd: Option<PathBuf>)` — `cwd` beats that of `from`; `command` splits its `Launch` into the two
  - note: tests that build `Effect::Spawn`: `src/server/core.rs:1047, 1232, 1303, 1500, 2568, 2589`
  - done: `cargo test --lib server::`
- [ ] 5. Say why a pane could not start (after: 4)
  - edit: `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core.rs:984-997`, `:1686-1695`, `src/server/runtime.rs:21-39`, `:582-600`, `:680-688`, `:897-919`
  - contract: `Event::SpawnFailed(String)` sets `notice`, made printable as `Reloaded(Err)` does (share it); `CoreMsg::SpawnFailed(String)` queued by `carry_out` after `spawn` queued `PaneExited`; same text as `command` returns: ``could not start `x`: ...`` or `could not start the shell: ...`; `command` itself shows no notice
  - done: `cargo test --lib server::`
- [ ] 6. Test it through a real session (after: 3, 5)
  - edit: `tests/session.rs` | read: `tests/session.rs:341-364`, `:621-629`, `:796-812`
  - contract: test `a_key_opens_its_program`: one key opens `/bin/sh -c "echo out-$((6 * 7)); sleep 60"` and shows `out-42`; another, bound to `/nonexistent`, shows `could not start`, and the next key typed clears it and reaches the shell
  - done: `cargo test --test session a_key_opens_its_program`

## Fresh session
- [ ] 7. Write `docs/decisions/0045-program-keys.md` from `git diff` + `PLAN.md`, and update `docs/architecture.md` (Configuration, Core)
  - read: `docs/decisions/0044-cli-control.md`
  - done: records shipped behavior and deviations; the full verify command in `CLAUDE.md` passes; plan archived as `docs/plans/archive/program-keys.md`

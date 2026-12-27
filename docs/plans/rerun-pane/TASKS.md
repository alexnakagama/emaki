# Tasks: rerun a finished pane
Status: not started

- [ ] 1. Remember a kept pane's command, and split starting from `spawn` (no behaviour change)
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:244-252,667-771,1458-1475`, `src/term.rs:60-73`
  - contract: `struct Kept { command: Option<(String, Vec<String>)>, cwd: Option<PathBuf> }`; `Core.kept: HashMap<PaneId, Kept>` replaces `kept_dirs`, set for every kept pane even without a cwd
  - contract: `fn start(&mut self, pane: PaneId, size: Size, options: PaneOptions, keep: bool) -> Result<io::Result<()>, Stop>` — `on_event`, `term::spawn`, `kept`, `RenderMsg::Open`; queues nothing on failure. `spawn` keeps its signature, builds the options and queues `PaneExited` on failure
  - done: `cargo test --lib server::runtime`
- [ ] 2. Add the command, its effect and its failure event
  - edit: `src/server/core/bindings.rs`, `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core/bindings.rs:18-70,274-362,587-620`, `src/server/core.rs:62-150,302-312,361-442,625-642,1083-1092`, `src/server/runtime.rs:23-45,344,610-665`
  - contract: `Command::Rerun`, named `rerun`, `('a', Command::Rerun)`; `NAMES` is 30 long; help line `&[Command::Close, Command::Rerun]` "close / run again"; in the `repeats` exclusion list
  - contract: `Effect::Rerun { pane: PaneId, size: Size }`, only if `focused_ended()`, size from `sizes`. It removes `ended` and `titles` of the pane, clears `notice`, sets `told_focus` to `None`, drops a `Grab::Select`, calls `keys.focus_lost()`
  - contract: `Event::RerunFailed(PaneId, String)` — ignored for a pane no longer in the layout; else `ended` = `"not started"`, `notice = printable(&error)`
  - contract: `CoreMsg::RerunFailed(PaneId, String)`; `Core::rerun(&mut self, pane: PaneId, size: Size) -> Result<Result<(), String>, Stop>` clones `self.options`, sets `command` and `cwd` from `kept`, calls `start` with `keep: true`; on failure queues `RerunFailed` and returns the `could_not_start` text
  - tests, in `core.rs` `mod ended`: same id and size, `Focus { focused: true }` after `Rerun`, given name kept and title dropped, nothing for a running pane, a failure leaves the pane ended, typing reaches the pane again
  - done: `cargo test --lib server::core`
- [ ] 3. Answer the CLI, and test against real programs
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:565-603,928-970,1005-1064`
  - contract: `command` calls `rerun` for `Effect::Rerun` and returns its error; with no such effect, `Err("the focused pane has no finished program to run again")`
  - tests: a rerun shows new output and `exited N` again, twice in a row; it starts in the first directory; a program deleted in between leaves the pane, its old output and the notice; the CLI error for a running pane; `rerun` with a program is refused
  - done: `cargo test --lib server::runtime`
- [ ] 4. Name the key in the notice of a finished pane
  - edit: `src/server/core/bindings.rs`, `src/server/core.rs` | read: `src/server/core/bindings.rs:545-556`, `src/server/core.rs:178-184,235-240,420-434,468-476,2719-2727`
  - contract: `Bindings::rerun_key(&self) -> Option<String>`; `State.rerun_key`, set in `new` and `apply`; second notice line `ctrl-b a runs it again`, left out when unbound
  - done: `cargo test --lib server::core`

--- session cut: server -> end to end ---

- [ ] 5. Test it end to end
  - edit: `tests/session.rs` | read: `tests/session.rs:654-700`
  - contract: `a_finished_program_runs_again` — a kept program that appends to a file and prints its line count, rerun once by `\x02a` and once by `runtime.run(&["run", "main", "rerun"])`; then Enter closes it
  - done: `cargo test --test session a_finished_program_runs_again`

## Fresh session
- [ ] 6. Update the docs from `git diff` + `PLAN.md`
  - edit: `docs/architecture.md`, `docs/decisions/0047-rerun-pane.md` (new) | read: `docs/architecture.md:142-155,198-199,235-240`, `docs/decisions/0046-keep-panes.md`
  - contract: the ADR records shipped behaviour and deviations from `PLAN.md`; the command list gains `rerun`
  - done: `grep -n rerun docs/architecture.md docs/decisions/0047-rerun-pane.md`
- [ ] 7. Run verify, then move `PLAN.md` to `docs/plans/archive/rerun-pane.md` with a `Status: done` line and delete `TASKS.md`
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

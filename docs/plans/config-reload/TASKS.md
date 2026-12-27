# Tasks: config reload
Status: not started

- [ ] 1. Let open screens change their highlight
  - edit: `src/term.rs`, `src/term/screen.rs`, and one-line fakes in `src/server/render/painter.rs`, `src/server/render/worker.rs` | read: `src/term.rs:310-321`, `src/term/screen.rs:345-400`, `src/term/screen.rs:1346-1364`
  - contract: `Screen::set_highlight(&mut self, highlight: Highlight)` — shows in the next snapshot; fakes ignore it
  - done: `cargo test --lib term::screen::tests::highlights`
- [ ] 2. Let the render thread change its settings
  - edit: `src/server/render/painter.rs`, `src/server/render/worker.rs` | read: `src/server/render/painter.rs:22-60`, `src/server/render/worker.rs:32-130`
  - contract: `RenderMsg::Configure { mouse: bool, theme: Theme, animation: Duration, highlight: Highlight }` -> `Painter::configure(&mut self, mouse, theme, animation, highlight)` — marks every pane stale; the worker then calls `request()`
  - done: `cargo test --lib server::render::painter::tests && cargo test --lib server::render::worker::tests`
- [ ] 3. Draw a notice
  - edit: `src/server/render/notice.rs` (new), `src/server/render.rs`, `src/server/render/compose.rs` | read: `src/server/render/prompt.rs:1-45`, `src/server/render/hint.rs:1-53`, `src/server/render/compose.rs:55-67`
  - contract: `Scene.notice: Vec<String>`, empty for none; `draw_notice(lines: &[String], accent: Color, into: &mut Frame)` — last rows, blanked first; wraps by display width; keeps the first rows if too tall
  - contract: drawn over the bar and under the prompt; hides the cursor if it covers it
  - done: `cargo test --lib server::render::notice::tests`

--- session cut: render -> core ---

- [ ] 4. Add the command and swap bindings in place
  - edit: `src/server/core/bindings.rs`, `src/server/core/keys.rs`, `src/server/core.rs` (empty arm in `State::run`) | read: `src/server/core/bindings.rs:11-40`, `src/server/core/bindings.rs:103-120`, `src/server/core/bindings.rs:261-326`, `src/server/core/bindings.rs:489-533`, `src/server/core/keys.rs:67-87`
  - contract: `Command::Reload`, named `reload`, default `r`, `repeats()` false; help line `detach / reload settings`
  - contract: `Keys::rebind(&mut self, bindings: Bindings)` — keeps mode, paste, held bytes and query
  - done: `cargo test --lib server::core::bindings::tests && cargo test --lib server::core::keys::tests`
- [ ] 5. Apply settings to the state
  - edit: `src/server/core.rs`, `src/server/runtime.rs` (empty `Effect::Reload` arm) | read: `src/server/core.rs:61-240`, `src/server/core.rs:366-374`, `src/server/core.rs:658-770`, `src/server/core.rs:820-922`
  - contract: `Effect::Reload`, pushed by `Command::Reload`; `Event::Reloaded(Result<Box<Settings>, String>)`
  - contract: `Ok` replaces all that `State::new` takes from `Settings` except `session`, then `set_view` with the last full size (new `State.size: Size`); notice `Settings reloaded`
  - contract: `Err` changes only the notice: one entry per line, control characters as spaces
  - contract: mouse off drops `grab`; activity off removes `Mark::Activity` and ignores `PaneActivity`; activity turned on clears `hidden`, so `settle` watches panes again
  - contract: `Event::Input` clears the notice unless all its actions are `Kind::Other` mouse events
  - done: `cargo test --lib server::core::tests`

--- session cut: core -> runtime ---

- [ ] 6. Load off the core thread and apply the result (after: 2, 5)
  - edit: `src/server/runtime.rs`, `src/server/daemon.rs`, `src/main.rs`, and the one `start` call in `src/server/socket.rs` tests | read: `src/server/runtime.rs:19-34`, `src/server/runtime.rs:158-300`, `src/server/runtime.rs:513-553`, `src/server/daemon.rs:16-45`, `src/main.rs:92-111`
  - contract: `pub type Load = fn() -> io::Result<(PaneOptions, Settings)>` in `runtime`; last parameter of `runtime::start` and `daemon::run`; `main` uses the same function to start
  - contract: `Effect::Reload` starts thread `reload`, which sends `CoreMsg::Reloaded(io::Result<Box<(PaneOptions, Settings)>>)`; failing to start it is reported as `Err`
  - contract: `Ok` replaces only `command`, `scrollback` and `highlight` in `Core.options`, sends `RenderMsg::Configure`, then applies `Event::Reloaded`
  - done: `cargo test --lib server::runtime::tests && cargo test --lib server::daemon::tests && cargo test --lib server::socket::tests`
- [ ] 7. Test it end to end
  - edit: `tests/session.rs` | read: `tests/session.rs:36-90`, `tests/session.rs:597-660`
  - contract: `reload_applies_the_file` — start on defaults, configure prefix `ctrl-a` and `status-bar = false`, `\x02r`, `stty size` says `24 80`, `\x01d` detaches
  - contract: `reload_keeps_the_settings_past_a_broken_file` — error visible, next key clears it, `\x02d` still detaches
  - done: `cargo test --test session reload`

## Fresh session
- [ ] 8. Write `docs/decisions/0043-config-reload.md` from `git diff` + `PLAN.md`; update `docs/architecture.md:85-87` and the "no reload" line at `docs/decisions/0015-configuration.md:34`
  - done: records shipped behavior and deviations from `PLAN.md`; `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

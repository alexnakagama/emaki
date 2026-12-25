# Tasks: visible UI
Status: not started

- [ ] 1. Expose workspace and column positions from `layout`
  - edit: `src/layout.rs`, `src/layout/workspaces.rs` | read: `src/layout.rs:61-90,261-300`, `src/layout/workspaces.rs:8-35,118-140`
  - contract: `pub struct ColumnMark { pub focused: bool, pub visible: bool }` (Debug, Clone, Copy, PartialEq, Eq); `Workspace::columns(&self) -> impl Iterator<Item = ColumnMark>`; `Workspaces::position(&self) -> (usize, usize)` = (active index, count) — partly visible is visible; trailing empty counted only if active
  - done: `cargo test layout`
- [ ] 2. Name keys and list bindings
  - edit: `src/server/core/bindings.rs` | read: `src/server/core/bindings.rs:10-141,159-244`
  - contract: `impl Display for Key`, the inverse of `FromStr`; `Bindings::help(&self) -> Vec<HelpLine>` with `pub struct HelpLine { pub keys: String, pub what: &'static str }` — one line per bound command, `Workspace(_)` keys share one; `Bindings::help_key(&self) -> Option<String>` e.g. `ctrl-b ?`
  - contract: `Command::Help`, named `help`, bound to `?`, does not repeat; no-op arm in `State::run` (`src/server/core.rs:180-218`)
  - done: `cargo test server::core::bindings`
- [ ] 3. Add the `accent` and `status-bar` settings
  - edit: `src/config.rs`, `src/server/core.rs` | read: `src/config.rs:107-170,260-320`, `src/server/core.rs:18-43`
  - contract: `Settings.accent: Color` (default `Indexed(2)`), `Settings.status_bar: bool` (default true); accepts `black red green yellow blue magenta cyan white` and `bright-` forms as `Indexed(0..=15)` — other names error on their line
  - done: `cargo test config::tests`

--- session cut: settings, layout -> render ---

- [ ] 4. Add the bar and help types to `Scene`
  - edit: `src/server/render.rs`, `src/server/core.rs` | read: `src/server/render.rs:20-73`, `src/server/core.rs:685-705`
  - contract: `Scene.bar: Option<Bar>`, `Scene.help: Option<Vec<HelpLine>>`, both `None` from `From<&Workspace>` and kept by `shifted`; `pub struct Bar { pub workspaces: usize, pub active: usize, pub columns: Vec<ColumnMark>, pub title: Option<String>, pub mode: BarMode, pub help_key: Option<String> }`; `pub enum BarMode { Normal, Prefix, Repeat, Scroll }`
  - done: `cargo test server::render`
- [ ] 5. Pass the accent through and dim unfocused panes
  - edit: `src/server/render/compose.rs`, `src/server/render/painter.rs`, `src/server/render/worker.rs` (also the call sites `src/server/render.rs:184`, `src/server/runtime.rs:145-148`) | read: `src/server/render/compose.rs:9-176`, `src/server/render/painter.rs:41-47,108-145`, `src/server/render/worker.rs:160-170,253`
  - contract: `compose(scene, snapshot, accent: Color, into)`, `Painter::new(animation, mouse, accent)`, `run(messages, animation, mouse, accent)`; `FOCUSED` is gone — halved cells dim too; focused pane's cells unchanged
  - done: `cargo test server::render`
- [ ] 6. Draw the status bar
  - edit: `src/server/render/bar.rs` (new), `src/server/render/compose.rs`, `Cargo.toml` | read: `src/server/render/compose.rs:16-34,84-110,170-176`, `src/server/render.rs:138-202`
  - contract: `pub(super) fn draw_bar(bar: &Bar, accent: Color, into: &mut Frame)` appends one row and raises `into.size.rows` by 1, after everything else is drawn — when narrow, drop title, then columns, then hint; wide characters use `Wide` + `Spacer`
  - done: `cargo test server::render`
- [ ] 7. Draw the help overlay
  - edit: `src/server/render/help.rs` (new), `src/server/render/compose.rs` | read: `src/server/render/compose.rs:84-129`
  - contract: `pub(super) fn draw_help(lines: &[HelpLine], accent: Color, into: &mut Frame)`: centred box over the strip, cursor hidden, called before `draw_bar` — clips to small views, last row `…`; halves wide characters it cuts
  - done: `cargo test server::render`

--- session cut: render -> core ---

- [ ] 8. Give `Keys` a help mode and report its mode (after: 2, 4)
  - edit: `src/server/core/keys.rs` | read: `src/server/core/keys.rs:27-57,68-160,164-284,337-360`
  - contract: `Mode::Help`, entered by `Command::Help`; `Keys::helping(&self) -> bool`; `Keys::bar_mode(&self) -> BarMode` (`Browse` is `Scroll`, `Help` is `Normal`) — swallow whole key via `key_len`; swallow the closing mouse report
  - done: `cargo test server::core::keys`
- [ ] 9. Reserve the bar's row and fill `Scene.bar` and `Scene.help` (after: 6-8)
  - edit: `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core.rs:92-151,239-243,451-460,560-600`, `src/server/runtime.rs:390-400,610-616`
  - contract: `State::new` and `set_view` lay out `rows - 1` when `status_bar` and `rows >= 2`; `draw` sets `bar` and `help`; tests get a `status_bar: false` settings helper, plus new tests with the bar on — a click on the bar focuses nothing; `daemon`/`socket` tests get the helper only if they fail
  - done: `cargo test server::`
- [ ] 10. Carry pane titles to the bar (after: 9)
  - edit: `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core.rs:46-58,92-106,229-236,497-557`, `src/server/runtime.rs:19-27,190-220,251-261`
  - contract: `Event::PaneTitle(PaneId, Option<String>)`, `CoreMsg::PaneTitle(PaneId, Option<String>)`, `State.titles: HashMap<PaneId, String>` — strip control characters, keep 256 chars, forget on close, ignore closed panes; an unfocused pane's title draws nothing
  - done: `cargo test server::`
- [ ] 11. Cover it end to end
  - edit: `tests/session.rs` | read: `tests/session.rs:216-300`
  - contract: bar shows `ctrl-b ? help`; `Ctrl-b ?` opens help and the next key closes it without reaching the shell; `status-bar = false` gives the shell all 24 rows (`stty size`)
  - done: `cargo test --test session`

## Fresh session
- [ ] 12. Write `docs/decisions/0020-visible-ui.md` from `git diff` + `PLAN.md`, and update `docs/architecture.md` (Keys, Configuration, Core, Rendering)
  - done: records shipped behaviour and deviations from `PLAN.md`; the verify command in `CLAUDE.md` passes

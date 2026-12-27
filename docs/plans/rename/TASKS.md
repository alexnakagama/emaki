# Tasks: Rename panes and workspaces
Status: not started

Line numbers are from commit 516e05f; earlier tasks shift later ones.

- [ ] 1. Give the prompt a label (4 files, as the field's type changes)
  - edit: `src/server/render.rs`, `src/server/render/prompt.rs`, `src/server/render/compose.rs`, `src/server/core.rs` | read: `src/server/render.rs:45-56`, `src/server/render/prompt.rs:1-85`, `src/server/render/compose.rs:55-67`, `src/server/core.rs:700-712`, `src/server/core.rs:1269-1276`
  - contract: `pub struct Prompt { pub label: &'static str, pub text: String }` in `render.rs` (Debug, Clone, PartialEq, Eq); `Scene.prompt: Option<Prompt>`
  - contract: `draw_prompt(prompt: &Prompt, accent: Color, into: &mut Frame)` — label in accent; its width replaces the fixed 1
  - contract: search passes label `"/"`; existing prompt tests keep their expected output; add one with a long label on a narrow row
  - done: `cargo test --lib server::render::prompt::tests && cargo test --lib server::core::tests::commands`

- [ ] 2. Add the commands, default keys and help lines
  - edit: `src/server/core/bindings.rs`, `src/server/core.rs` | read: `src/server/core/bindings.rs:12-95`, `src/server/core/bindings.rs:236-281`, `src/server/core/bindings.rs:446-470`, `src/server/core.rs:251-262`
  - contract: `Command::RenamePane` = `rename-pane` = `,`; `Command::RenameWorkspace` = `rename-workspace` = `.`; `NAMES` becomes 23 long
  - contract: both in the `repeats()` exclusion list; one `"rename"` line each under Panes and Workspaces in `HELP`; `HINTS` unchanged
  - contract: `State::run` arm for both does nothing: `Keys` opens the prompt
  - done: `cargo test --lib server::core::bindings::tests`

- [ ] 3. Read the name at the prompt (after: 2)
  - edit: `src/server/core/keys.rs`, `src/server/core.rs` | read: `src/server/core/keys.rs:20-70`, `src/server/core/keys.rs:108-150`, `src/server/core/keys.rs:253-408`, `src/server/core/keys.rs:789-870`, `src/server/core.rs:768-797`
  - contract: `pub(super) enum Rename { Pane, Workspace }` (Copy); `Mode::Rename(Rename)`; `Action::Rename(Rename, String)`, ignored in `update` until task 4
  - contract: `Keys::run` maps the two commands to `Mode::Rename(_)` and clears `query`
  - contract: `edit_query` serves both prompts; leaving goes to `Scroll` for search, `Normal` for rename; Enter on empty emits only for rename
  - contract: the prefix key at a rename prompt goes to `Mode::Prefix`, without `Scroll::Stop`
  - contract: `prompt()` covers both; add `renaming(&self) -> Option<Rename>`; `reads_keys` true; `scrolling` false; `bar_mode` Normal
  - contract: a press or wheel closes it unreported (as `helping()` at :117); `start_paste` goes `Nowhere`; `focus_lost` closes it
  - tests: one read `\x02,ab\r`, split UTF-8 key, empty Enter, Esc, backspace on empty, press, paste, focus lost, kitty Enter and Esc
  - done: `cargo test --lib server::core::keys::tests`

- [ ] 4. Keep the names and show the pane's (after: 1, 3)
  - edit: `src/server/core.rs` | read: `src/server/core.rs:134-176`, `src/server/core.rs:320-333`, `src/server/core.rs:633-712`, `src/server/core.rs:768-839`, `src/server/core.rs:2178-2365`
  - contract: `State.pane_names: HashMap<PaneId, String>`, `State.workspace_names: HashMap<u64, String>`
  - contract: `fn rename(&mut self, target: Rename, text: &str)` — trim, keep `TITLE_LIMIT` chars, empty removes; no focused pane: nothing
  - contract: `close` drops the pane's name; `settle` retains only ids in `workspaces.iter()`
  - contract: `BarPane.name` = pane name, else title, else `shell`; prompt labels `"Rename pane: "` and `"Rename workspace: "`
  - tests: name beats a later title, clearing shows that title, name follows `move-pane-down`, name forgotten on close
  - done: `cargo test --lib server::core::tests::bar`

--- session cut: core -> bar ---

- [ ] 5. Show workspace names in the bar (after: 4; 5 files, mostly test literals)
  - edit: `src/server/render.rs`, `src/server/render/bar.rs`, `src/server/core.rs`, `src/server/render/compose.rs`, `src/server/render/painter.rs` | read: `src/server/render.rs:57-84`, `src/server/render/bar.rs:36-57`, `src/server/render/bar.rs:109-247`, `src/server/core.rs:671-700`
  - contract: `pub struct BarWorkspace { pub name: Option<String>, pub mark: Option<Mark> }` (Debug, Clone, Default, PartialEq, Eq); `Bar.workspaces: Vec<BarWorkspace>`
  - contract: `fn workspaces(bar: &Bar, word: bool, names: Names, theme: &Theme)` — `Named(limit)` cuts with `cut`; other steps show numbers only
  - callers to fix: `core.rs:1460-1519`, `compose.rs:469`, `painter.rs:498`, `bar.rs:384-771` (`workspaces: vec![..]`)
  - tests: named beside unnamed, each narrowing step, `bar_target` over a named workspace, core name survives another workspace being removed
  - done: `cargo test --lib server::render && cargo test --lib server::core::tests`

- [ ] 6. Run verify, then try it in a real session: rename both, detach, reattach
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

## Fresh session
- [ ] 7. Write `docs/decisions/0041-names.md` from `git diff` + `PLAN.md`; update Keys, Configuration (command list) and Rendering in `docs/architecture.md`
  - done: records shipped behaviour and deviations from `PLAN.md`; `grep -n rename-pane docs/architecture.md` matches

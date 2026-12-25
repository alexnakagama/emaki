# Tasks: readable UI
Status: not started

- [ ] 1. Give each column mark its focused pane
  - edit: `src/layout.rs` | read: `src/layout.rs:59-78`, `src/layout.rs:219-280`, `src/layout.rs:474-486`
  - contract: `ColumnMark { pane: PaneId, focused: bool, visible: bool }` — `pane` is the column's own focused pane
  - edit too: the `ColumnMark` literal in `src/server/render/bar.rs:189`
  - done: `cargo test --lib layout::`
- [ ] 2. Group the help and add hints to the bindings
  - edit: `src/server/core/bindings.rs`, `src/server/render/help.rs` | read: `src/server/core/bindings.rs:32-55`, `:155-160`, `:260-290`, `:434-453`, `src/server/render/help.rs:17-100`
  - contract: `enum HelpLine { Heading { name: &'static str, what: &'static str }, Keys { keys: String, what: &'static str } }`
  - contract: `HELP` lists groups of `(&[Command], &str)`; keys of one command joined by space, commands by ` / `: `h left / l right  focus left / right`
  - contract: Panes (stacked in a column): open below, close, focus up / down. Columns (side by side): open, focus left / right, cycle width, shrink / grow, move to the workspace above / below. Workspaces (strips above and below): above / below, go to. Session: scroll mode, scroll up a page, detach, help
  - contract: a command without a key is left out of its line, an empty line or group too; at most 20 lines by default, so the box fits 23 rows
  - contract: `struct KeyHint { keys: String, what: &'static str }`, `Bindings::hints(&self) -> Vec<KeyHint>`, first bound key per command: `c new`, `v split below`, `x close`, `h j k l focus`, `r width`, `[ scroll`, `K J workspace`, `d detach`, `? all keys`
  - contract: `Bindings::empty_hint(&self) -> Vec<String>`: `Empty workspace`, `ctrl-b c  open a pane`, `ctrl-b K  workspace above`; unbound lines left out
  - contract: `draw_help` draws headings in the accent, keys lines below them; keep the cut with `…`
  - done: `cargo test --lib -- core::bindings render::help`

--- session cut: core data -> scene and bar ---

- [ ] 3. Carry names, hints and the empty hint in the scene (after: 1, 2)
  - edit: `src/server/render.rs`, `src/server/core.rs`, `src/server/render/bar.rs` | read: `src/server/render.rs:22-115`, `src/server/core.rs:119-180`, `:495-512`, `:1519-1620`
  - contract: `BarColumn { name: String, focused: bool, visible: bool }`; `Bar.columns: Vec<BarColumn>`; `Bar.title` removed; `Bar.hints: Vec<KeyHint>`, filled only in `BarMode::Prefix`
  - contract: `Scene.hint: Vec<String>`, filled only when the active workspace has no pane; `shifted` keeps it
  - contract: name = `titles[mark.pane]`, else `"shell"`; `bar.rs` only has to compile here, and the bar tests may wait for task 4
  - done: `cargo test --lib core::tests`
- [ ] 4. Draw the normal bar with words (after: 3)
  - edit: `src/server/render/bar.rs` | read: `src/server/render/bar.rs:1-125`, `:180-280`
  - contract: `Workspace [1] 2`, then ` │ ` before each column; `n name` cut to 24 cells with `…`; hidden left `‹ n name`, hidden right `n name ›`, both `Color::Indexed(8)`; focused in accent
  - contract: too narrow: names cut to 12, then numbers only, then no columns, then `1 2` without the word, then no right end
  - contract: right side as today, but `REPEAT  no prefix needed` and `SCROLL  v select  y copy  q quit`
  - done: `cargo test --lib render::bar`
- [ ] 5. Draw the key hints after the prefix (after: 4)
  - edit: `src/server/render/bar.rs` | read: `src/server/render/bar.rs:1-125`
  - contract: `BarMode::Prefix` fills the row: `PREFIX` in accent, then each hint with its keys in accent, two cells apart
  - contract: too narrow: hints go from the end, but the last (`? all keys`) stays longest; default hints through `[ scroll` and `? all keys` fit 80 cells
  - done: `cargo test --lib render::bar`
- [ ] 6. Draw the hint of an empty workspace (after: 3)
  - edit: `src/server/render/hint.rs` (new), `src/server/render.rs`, `src/server/render/compose.rs` | read: `src/server/render/help.rs:17-72`, `src/server/render/compose.rs:19-45`
  - contract: `pub(super) fn draw_hint(lines: &[String], into: &mut Frame)` — centred, no box, cut to the view; drawn before the help
  - done: `cargo test --lib -- render::hint render::compose`

--- session cut: render -> end to end ---

- [ ] 7. Cover it end to end and look at it (after: 5, 6)
  - edit: `tests/session.rs` | read: `tests/session.rs:376-408`
  - contract: `ctrl-b` alone shows `all keys`; after it `2` shows `Empty workspace`; the help test finds the reworded lines; the host is 80x24
  - check by eye in a real terminal at 80 and 120 columns: three columns, a stack, `ctrl-b`, `ctrl-b ?`, `ctrl-b 2`
  - done: `cargo test --test session`

## Fresh session
- [ ] 8. Write `docs/decisions/0021-readable-ui.md` from `git diff` + `PLAN.md`; mark what it supersedes in 0020; update `docs/architecture.md:142-161`
  - done: records shipped behaviour and deviations from `PLAN.md`; `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` passes

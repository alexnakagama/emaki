# Tasks: Theme, styled bar and joined separators
Status: not started

- [ ] 1. Add `Theme` and widen the config colour parser
  - edit: `src/server/render/theme.rs` (new), `src/server/render.rs`, `src/config.rs` | read: `src/config.rs:209-230`, `src/config.rs:283-323`
  - contract: `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub struct Theme { pub accent, on_accent, separator, muted, bar_text, bar_background: Color }`, `Default` per `PLAN.md`; re-export as `render::Theme`
  - contract: rename `Accent` to `ThemeColor(Color)`; also accept `default` and `#rrggbb` — other forms keep the `unknown colour` error
  - done: `cargo test --lib config::`
- [ ] 2. Replace `Settings::accent` with `theme`, read from `[theme]`
  - edit: `src/config.rs`, `src/server/core.rs`, `src/server/runtime.rs` | read: `src/config.rs:107-144`, `src/server/core.rs:18-42`, `src/server/runtime.rs:143-149`
  - contract: `Settings { theme: Theme, .. }`; `File.theme: ThemeTable` (`serde(default)`, `deny_unknown_fields`, kebab-case, all `Option<ThemeColor>`)
  - contract: `accent` and `theme.accent` both set → `Err` naming both; runtime still passes `theme.accent`
  - done: `cargo test --lib config::`
- [ ] 3. Pass `Theme` through the renderer (signature swap, so over 3 files)
  - edit: `src/server/runtime.rs`, `src/server/render/{worker,painter,compose}.rs`, `src/server/render.rs` | read: `src/server/render/worker.rs:160-168`, `src/server/render/painter.rs:18-41`, `src/server/render/painter.rs:108-113`, `src/server/render.rs:190-205`
  - contract: `run(messages, mouse: bool, theme: Theme)`, `Painter::new(mouse: bool, theme: Theme)`, `compose(scene, snapshot, theme: &Theme, into)`
  - contract: drop `UNFOCUSED`; `line(ch: char, color: Color) -> Cell`; idle lines use `theme.separator`; bar, help and prompt still get `theme.accent`
  - done: `cargo test --lib server::render`
- [ ] 4. Join separators where they meet
  - edit: `src/server/render/compose.rs` | read: `src/server/render/compose.rs:160-201`, `src/server/render/compose.rs:475-503`, `src/layout/tree.rs:208-240`
  - contract: `fn join(ch: char, arm: Arm) -> char`, `enum Arm { Up, Down, Left, Right }`; gives `├ ┤ ┬ ┴ ┼`, any other `ch` unchanged
  - contract: after drawing a line, join the cells just before and after it, if in view; change only `ch`
  - tests: each T, a cross from both sides, an end outside the view
  - done: `cargo test --lib server::render::compose`

--- session cut: compose -> bar ---

- [ ] 5. Give bar spans a background, with no visible change
  - edit: `src/server/render/bar.rs`, `src/server/render/help.rs`, `src/server/render/prompt.rs` | read: `src/server/render/bar.rs:174-228`, `src/server/render/help.rs:66-82`, `src/server/render/prompt.rs:30`
  - contract: `pub(super) struct Span { text: String, fg: Color, bg: Color }`, `pub(super) fn colored(text: &str, fg: Color) -> Span`; `plain` and `width` keep their signatures
  - contract: `write` sets `bg` on both cells of a wide character
  - done: `cargo test --lib server::render`
- [ ] 6. Restyle the bar (after: 3)
  - edit: `src/server/render/bar.rs`, `src/server/render/compose.rs` | read: `src/server/render/bar.rs:26-172`, `src/server/render/bar.rs:231-410`
  - contract: `draw_bar(bar: &Bar, theme: &Theme, into: &mut Frame)`; `fn badge(text: &str, theme: &Theme) -> Span` is `" text "`, `on_accent` on `accent`
  - contract: badges are the active workspace, focused pane, `PREFIX`, `REPEAT`, `SCROLL`; other items are padded in `muted`; hint keys stay `accent`
  - contract: `DIVIDER` is `"│"` in `separator`, once, before the first pane only; none without panes
  - contract: last, cells of the row with `Default` fg or bg take `bar_text` or `bar_background`
  - tests: update strings and widths; add fill, muted and bar background cases
  - done: `cargo test --lib server::render::bar`

--- session cut: render -> term ---

- [ ] 7. Make match and selection colours a pane option (new field, so over 3 files)
  - edit: `src/term.rs`, `src/term/{pane,screen,testing}.rs`, `src/main.rs`, `src/server/{daemon,socket,runtime}.rs` | read: `src/term.rs:43-54`, `src/term/screen.rs:26-57`, `src/term/screen.rs:228-245`, `src/term/screen.rs:978-1010`
  - contract: `pub struct Highlight { pub text: Color, pub background: Color, pub selection: Option<Color> }` (`Copy`), `Default` per `PLAN.md`; `PaneOptions.highlight: Highlight`
  - contract: `PaneScreen::new(size, scrollback, highlight, listener)`; `Some(color)` sets `bg` and clears `inverse`, `None` toggles `inverse` as now
  - done: `cargo test --lib term::`
- [ ] 8. Read the highlight colours from `[theme]` (after: 2, 7)
  - edit: `src/config.rs`, `src/main.rs` | read: `src/config.rs:27-45`, `src/main.rs:46-54`
  - contract: keys `match-text`, `match-background`, `selection`; `Config.highlight: Highlight`, passed into `PaneOptions`
  - done: `cargo test --lib config:: && cargo check --all-targets`

## Fresh session
- [ ] 9. Write `docs/decisions/0025-theme.md` from `git diff` + `PLAN.md`; update the config block and `accent` text in `docs/architecture.md:65-98`
  - done: records shipped behaviour, every `[theme]` key with its default, and deviations from `PLAN.md`

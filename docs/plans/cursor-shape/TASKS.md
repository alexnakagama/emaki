# Tasks: Cursor shape passthrough
Status: not started

- [ ] 1. Report the cursor's style in snapshots
  - edit: `src/term.rs`, `src/term/screen.rs` | read: `src/term.rs:81-92,166-180`, `src/term/screen.rs:44-65,212-275,449-463,571-580`
  - contract: `pub enum CursorShape { Block, Underline, Bar }`; `pub struct CursorStyle { pub shape: CursorShape, pub blinking: bool }`; `Snapshot.cursor_style: Option<CursorStyle>`
  - contract: `default_cursor_style` and `vi_mode_cursor_style` are `HollowBlock`; read `term.cursor_style()`, not `content.cursor.shape`, so a hidden cursor keeps its style
  - test `cursor_style_*`: unset, `CSI 1 q` to `CSI 6 q`, `CSI 0 q`, `ESC c`, `CSI ?12l` while unset, hidden, scroll mode and back
  - done: `cargo test --lib term::screen::tests::cursor_style`

--- session cut: term -> server::render ---

- [ ] 2. Carry the style in `Frame` and write it in `diff`
  - edit: `src/server/render.rs`, `src/server/render/diff.rs` | read: `src/server/render.rs:111-138`, `src/server/render/diff.rs:9-68,196-214`
  - contract: `Frame.cursor_style: Option<CursorStyle>`, `None` in `Frame::blank`; `write_modes` sends `CSI n q` on a change or without a `prev`: `None` 0, block 1/2, underline 3/4, bar 5/6 (blinking/steady)
  - extend `a_change_of_mode_alone_is_sent`; a first frame with `None` sends `CSI 0 q`
  - done: `cargo test --lib server::render::diff`
- [ ] 3. Take the style from the focused pane and keep it through slides and cropping
  - edit: `src/server/render/painter.rs`, `src/server/render/slide.rs`, `src/server/render/viewer.rs` | read: `painter.rs:131-145,324-360`, `slide.rs:36-50,128-138`, `viewer.rs:36-42,194-204` (all in `src/server/render/`)
  - contract: `None` without a focused pane; `blend` takes that of `to`; `fit` copies it
  - extend `modes_follow_the_focused_pane` (including the fresh client), `takes_the_modes_of_the_arriving_side_without_its_cursor`, `the_modes_are_kept`
  - done: `cargo test --lib server::render`
- [ ] 4. Test it end to end
  - edit: `tests/session.rs` | read: `tests/session.rs:181-185,225-236,322-350`
  - contract: `printf '\033[6 q'` in a pane gives the host a steady bar; after detaching it is `None`
  - done: `cargo test --test session cursor_style`

## Fresh session
- [ ] 5. Write `docs/decisions/0031-cursor-shape.md` from `git diff` + `PLAN.md`; update `docs/architecture.md:214-217` and point to it from `0008:38` and `0018:45`
  - done: records shipped behavior and deviations from `PLAN.md`; then `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

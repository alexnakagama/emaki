# Tasks: Vertical workspace slide
Status: not started

- [ ] 1. Pin that workspace ids increase from top to bottom
  - edit: `src/layout/workspaces.rs` | read: `src/layout/workspaces.rs:126-148`, `src/layout/workspaces.rs:292-430`
  - contract: assert strictly ascending `id()` over `list` in the exhaustive op test; say so in the `Workspaces` doc comment. No behaviour change
  - done: `cargo test --lib layout::workspaces`
- [ ] 2. Add the `animation` setting
  - edit: `src/config.rs`, `src/server/core.rs` | read: `src/config.rs:103-180`, `src/config.rs:234-250`, `src/config.rs:302-350`, `src/server/core.rs:18-45`; old code: `git show 6e306d4 -- src/config.rs`
  - contract: `Settings.animation: Duration`, default 150 ms; file value 0..=1000, error `animation is 0 to 1000 milliseconds`. Replace the `unknown field `animation`` case at `src/config.rs:431` with `animation = 1001`
  - done: `cargo test --lib config::`

--- session cut: settings -> render ---

- [ ] 3. Add the pure slide and blend
  - edit: `src/server/render/slide.rs` (new), `src/server/render.rs` (`mod slide;`) | read: `src/server/render.rs:107-145`; old code: `git show 6e306d4:src/server/render/slide.rs` (take `Slide`, drop `distance`)
  - contract: `Slide::new(from: i32, start: Instant, duration: Duration) -> Option<Slide>` — `None` if either is zero
  - contract: `Slide::offset(&self, now: Instant) -> Option<i32>` — rows still to go, `None` once 0
  - contract: `blend(from: &Frame, to: &Frame, offset: i32, into: &mut Frame)` — equal sizes; `to` is moved down by `offset`, `from` fills the rest; positive arrives from below; no cursor
  - done: `cargo test --lib render::slide` (both directions, offset 0, offset ±rows)
- [ ] 4. Split `compose` into panes and overlays
  - edit: `src/server/render/compose.rs` | read: `src/server/render/compose.rs:17-50`, `src/server/render/bar.rs:46-54`
  - contract: `pub(super) fn draw_area<'a>(scene: &Scene, snapshot: impl Fn(PaneId) -> Option<&'a Snapshot>, theme: &Theme, into: &mut Frame)` — panes, lines, hint
  - contract: `pub(super) fn draw_overlays(scene: &Scene, theme: &Theme, into: &mut Frame)` — help, bar (adds a row), prompt, in that order
  - contract: `compose` keeps its signature and calls both; existing tests pass unchanged
  - done: `cargo test --lib render::compose`
- [ ] 5. Slide in the painter and keep drawing until it ends (after: 2, 3, 4)
  - edit: `src/server/render/painter.rs`, `src/server/render/worker.rs`, `src/server/runtime.rs` | read: `src/server/render/painter.rs:19-127`, `src/server/render/painter.rs:187-230`, `src/server/render/worker.rs:126-165`, `src/server/render/worker.rs:235-265`, `src/server/runtime.rs:148-155`; old tests: `git show 6e306d4 -- src/server/render/painter.rs src/server/render/worker.rs`
  - contract: `Painter::new(mouse: bool, theme: Theme, animation: Duration)`, `paint(&mut self, now: Instant, out: &mut Vec<u8>)`, `sliding(&self) -> bool`; `run(messages, mouse, theme, animation)`
  - contract: `paint` starts a slide of `+rows` if the new id is higher, `-rows` if lower; a size change ends it; `forget_frame` drops the slide and the kept area
  - contract: `Worker::draw` calls `pacer.request()` after `pacer.drawn()` while `sliding()`
  - tests: down and up; bar row still; cursor hidden, then back; `J`+`K` before a paint does not slide; switch midway starts from the shown picture; resize and attach jump; worker stops drawing at the end; a late ack skips to the end
  - done: `cargo test --lib server::r` (covers `render` and `runtime`)

## Fresh session
- [ ] 6. Write `docs/decisions/0027-workspace-slide.md` from `git diff` + `PLAN.md`, and update the docs
  - edit: `docs/decisions/0027-workspace-slide.md` (new), `docs/architecture.md`, status lines of `docs/decisions/0013-workspaces.md` and `docs/decisions/0016-animation.md` | read: `docs/architecture.md:70-112`, `docs/architecture.md:160-200`
  - contract: records shipped behaviour, deviations from `PLAN.md`, and measured KB per slide as in 0016; `animation = 150` in the config example
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

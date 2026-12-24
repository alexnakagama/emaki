# Tasks: Animation
Status: not started

Line numbers are from commit f0aac3c; earlier tasks shift them, so search by symbol if they miss.

- [ ] 1. Give each workspace an id
  - edit: `src/layout.rs`, `src/layout/workspaces.rs` | read: `src/layout.rs:48-70`, `src/layout/workspaces.rs:5-21,116-131`
  - contract: `Workspace::id(&self) -> u64`; `Workspace::new` gives 0, `Workspaces` numbers its own from 0 and never reuses one
  - test: ids survive `tidy` removing a workspace above, and `move_column_down` changes the active id
  - done: `cargo test layout::`
- [ ] 2. Report separators and dividers beyond the view's sides
  - edit: `src/layout.rs`, `src/server/render.rs`, `src/server/render/compose.rs` | read: `src/layout.rs:246-310,494-519,679-692`, `src/server/render/compose.rs:131-165,232-238`
  - contract: `Workspace::separators(&self) -> impl Iterator<Item = i32>`, all of them; `dividers` drops only its horizontal filter
  - contract: `Placement::overlaps(&self, cols: u16, rows: u16) -> bool`, used by `visible`
  - contract: `Scene.separators: Vec<i32>`; `draw_separators` skips those outside `0..cols`
  - also: replace the two "outside the view are left out" layout tests; end `Scene` literals in compose tests with `..Scene::default()`
  - done: `cargo test layout:: && cargo test server::render`
- [ ] 3. Carry the whole strip in `Scene` and cull it in `Painter`
  - edit: `src/server/render.rs`, `src/server/render/painter.rs`, `src/server/core.rs` | read: `src/server/render.rs:19-83`, `src/server/render/painter.rs:19-94`, `src/server/core.rs:339-350`
  - contract: `Scene.workspace: u64` (new field); `Scene.panes` comes from `Workspace::panes()`
  - contract: `Scene::shifted(&self, by: i32) -> Scene` — adds `by` to every x (saturating), drops what misses the view
  - contract: `Painter.view: Scene` = `scene.shifted(0)`, set in `set_scene`; `dirty` and `paint` use it, not `scene`
  - also: `scene_takes_what_is_in_view` tests `shifted(0)`; `an_empty_workspace_draws_no_panes` expects `workspace: 1`
  - done: `cargo test server::render && cargo test server::core`

--- session cut: scene -> motion ---

- [ ] 4. Add the pure slide
  - edit: `src/server/render/slide.rs` (new), `src/server/render.rs` | read: `src/server/render/pacer.rs:1-100`
  - contract: `Slide::new(from: i32, start: Instant, duration: Duration) -> Option<Slide>` — `None` if either is zero
  - contract: `Slide::offset(&self, now: Instant) -> Option<i32>` — `from * (1 - t)^3` rounded; `None` once that is 0
  - contract: `distance(old: &Scene, new: &Scene) -> Option<i32>` — anchor's old x minus new x; `None` means jump
  - test: monotonic to the end; focus right, open, close focused, close to the left (`Some(0)`), moved column (`None`), new view size (`None`)
  - done: `cargo test server::render::slide`
- [ ] 5. Slide in `Painter`
  - edit: `src/server/render/painter.rs`, `src/server/render/worker.rs` (call sites) | read: `src/server/render/painter.rs:57-93,177-247`, `src/server/render/worker.rs:73-83,116-127`
  - contract: `Painter::new(animation: Duration)`; `Default` keeps it zero, so existing tests do not slide
  - contract: `set_scene(&mut self, scene: Scene, now: Instant)` — new slide starts from `distance` + offset last shown
  - contract: `paint(&mut self, now: Instant, out: &mut Vec<u8>)` — rebuilds `view` at the current offset, then ends a finished slide
  - contract: `sliding(&self) -> bool`; `forget_frame` also ends the slide and resets `view`
  - test: a pane leaving the view is drawn midway, one never in view is not copied, a second scene midway does not jump
  - done: `cargo test server::render::painter`
- [ ] 6. Keep the render thread drawing while it slides
  - edit: `src/server/render/worker.rs`, `src/server/runtime.rs` | read: `src/server/render/worker.rs:116-162,204-271`, `src/server/runtime.rs:139-147`
  - contract: `run(messages: Receiver<RenderMsg>, animation: Duration)`; `runtime::start` passes `Duration::ZERO` for now
  - contract: `draw` calls `pacer.request()` after `pacer.drawn(..)` while `painter.sliding()`
  - test: acked frames follow one scene until the final one, then quiet; an ack withheld past the duration gives the final frame next
  - done: `cargo test server::render::worker`

--- session cut: render -> config ---

- [ ] 7. Add the `animation` setting and turn it on
  - edit: `src/config.rs`, `src/server/core.rs`, `src/server/runtime.rs` | read: `src/config.rs:102-135,176-185,251-319`, `src/server/core.rs:14-32,519-530`, `src/server/runtime.rs:139-147`
  - contract: `Settings.animation: Duration`, default 150 ms; `animation = <ms>`, 0 to 1000, else "animation is 0 to 1000 milliseconds"
  - contract: `runtime::start` passes `settings.animation` to `render::run`
  - also: by hand, slide across full-width columns at 200x50 and note bytes per frame and any cursor flicker for the ADR
  - done: `cargo test config:: && cargo test server::runtime && cargo test --test session`

## Fresh session
- [ ] 8. Write `docs/decisions/0016-animation.md` from `git diff` + `PLAN.md`; update `docs/architecture.md` (intro, configuration block, rendering, hard parts, milestone 4) and the status in `CLAUDE.md`
  - done: records shipped behaviour, the measured byte cost and deviations from `PLAN.md`

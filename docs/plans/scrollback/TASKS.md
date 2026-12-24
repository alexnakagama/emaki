# Tasks: scrollback viewing
Status: not started

- [ ] 1. Let a pane's terminal scroll
  - edit: `src/term.rs`, `src/term/screen.rs`; one-line test fixes in `src/server/render/compose.rs:174`, and the `Screen` fakes at `painter.rs:104`, `worker.rs:175` | read: `src/term.rs:50-76,143-149`, `src/term/screen.rs:17-101`
  - contract: `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Scroll { Start, LineUp, LineDown, HalfUp, HalfDown, PageUp, PageDown, Top, Bottom, Stop }`
  - contract: `pub struct ScrollPosition { pub offset: usize, pub history: usize }`; `Snapshot` gains `pub scroll: Option<ScrollPosition>`, `Some` only while scrolling
  - contract: `Screen::scroll(&mut self, scroll: Scroll)` — every step but `Stop` sets `PaneScreen::scrolling`; half a page is at least 1 line
  - contract: `snapshot` scrolls to the bottom first when `!scrolling` and the offset is not 0
  - tests: each step and its clamping; view holds while output arrives; `Stop` returns to live; `Stop` on the alternate screen, then `ESC[?1049l`, shows live output; resize while scrolled
  - done: `cargo test term::screen`

--- session cut: term -> render ---

- [ ] 2. Carry scroll steps through the render thread
  - edit: `src/server/render/painter.rs`, `src/server/render/worker.rs` | read: `painter.rs:12-86,104-200`, `worker.rs:28-95,175-260`
  - contract: `Painter::scroll(&mut self, pane: PaneId, scroll: Scroll)` marks the pane stale; `RenderMsg::Scroll(PaneId, Scroll)` then `pacer.request()` — copy the `Resize` path; unknown pane is ignored
  - done: `cargo test server::render`
- [ ] 3. Draw the position label
  - edit: `src/server/render/compose.rs` | read: `compose.rs:36-93,114-139,150-222`
  - contract: `[offset/history]` right-aligned on the pane's first row within its visible columns, in the `FOCUSED` colour; not drawn if it does not fit or that row is out of view
  - contract: a wide character cut by the label's left edge becomes `half(cell)`
  - done: `cargo test server::render::compose`

--- session cut: render -> core ---

- [ ] 4. Parse scroll mode keys
  - edit: `src/server/core/keys.rs` | read: `keys.rs:10-179,187-202,324-364`
  - contract: `Command::Scroll(Scroll)`, never `repeats()`; `Mode::Scroll`; `Keys::run` enters it for any step but `Stop`
  - contract: `binding` adds `[` -> `Start`, `ESC[5~` -> `PageUp`; new `fn scroll_binding(input: &[u8]) -> Option<(Scroll, usize)>` holds the in-mode keys from PLAN.md
  - contract: `Esc` leaves only when it is the last byte of the read; unbound keys take `key_len`
  - contract: `PREFIX` in `Mode::Scroll` emits `Scroll(Stop)`, then `Mode::Prefix`
  - contract: `pub(super) fn stop_scrolling(&mut self)` — `Mode::Scroll` to `Normal`, else nothing
  - done: `cargo test server::core::keys`
- [ ] 5. Emit scroll effects and route them (after: 2, 4)
  - edit: `src/server/core.rs`, `src/server/runtime.rs` | read: `core.rs:28-46,98-129,177-208,522-550`, `runtime.rs:221-238,300-395`
  - contract: `Effect::Scroll { pane: PaneId, scroll: Scroll }` for the focused pane -> `RenderMsg::Scroll`; no `Draw` of its own
  - contract: `Event::PaneExited` calls `keys.stop_scrolling()` if the focused pane changed — else the next pane ignores typing
  - tests: focus command while scrolling gives `Stop` for the old pane before the `Draw`; scrolled pane exits, next key is written to the new one; another pane exits, mode stays; model test (`core.rs:587`) gets a `Scroll` arm asserting the pane exists
  - tests (runtime): print more lines than fit, `\x02[g` shows the first line and a label, `x` is not sent, `q` shows live output
  - done: `cargo test server::`

## Fresh session
- [ ] 6. Write `docs/decisions/0014-scrollback.md` from `git diff` + `PLAN.md`; update the scrollback statements in `docs/architecture.md` (lines 4-5, 60-72, 134) and the status in `CLAUDE.md`
  - done: records shipped behaviour, the risks that remain and deviations from `PLAN.md`; `grep -n -i scroll docs/architecture.md CLAUDE.md` shows nothing stale

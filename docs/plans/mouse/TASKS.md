# Tasks: Mouse support
Status: not started

- [ ] 1. Add mouse steps to `Scroll` and carry them out in `PaneScreen::scroll`
  - edit: `src/term.rs`, `src/term/screen.rs` | read: `src/term.rs:66-98`, `src/term/screen.rs:66-98,160-213`
  - contract: `Scroll::{Lines(i32), SelectFrom { col: u16, row: u16 }, SelectTo { col: i32, row: i32 }, Yank}`; view coordinates of the pane, 0-based
  - contract: `Lines` is `page`, up if positive. `SelectFrom` replaces the selection (`Simple`) and needs `include_all`, or `vi_goto_point` ignores it. `SelectTo` clamps; row outside scrolls 1 line first. `Yank` copies and clears but keeps scrolling; send to the listener only after `drop(term)`
  - done: `cargo test --lib term::screen::tests::`
- [ ] 2. Add mouse modes and carry them to the core
  - edit: `src/term.rs`, `src/server/core.rs`, `src/server/runtime.rs` | read: `src/term.rs:26-40,123-131`, `src/server/core.rs:39-108,233-283`, `src/server/runtime.rs:18-27,195-215,249-260`
  - contract: `pub struct MouseModes { pub reports: Reports, pub sgr: bool, pub wheel_keys: bool, pub app_cursor: bool }`, `pub enum Reports { Off, Clicks, Drags }`, both `Copy + Default + Eq`
  - contract: `PaneEvent::Mouse(MouseModes)` -> `CoreMsg::PaneMouse(PaneId, MouseModes)` -> `Event::PaneMouse(PaneId, MouseModes)` -> `State.mouse: HashMap<PaneId, MouseModes>`; entry removed in `State::close`, late events for closed panes ignored
  - done: `cargo test --lib server::core::tests::`
- [ ] 3. Send `PaneEvent::Mouse` from `snapshot` when the modes change
  - edit: `src/term/listener.rs`, `src/term/screen.rs` | read: `src/term/listener.rs:15-50`, `src/term/screen.rs:20-43,99-150`
  - contract: `Listener::mouse(&self, modes: MouseModes)`; last sent value kept in `PaneScreen`, starts at default; call it after unlocking
  - contract: `MOUSE_REPORT_CLICK` -> `Clicks`; `MOUSE_DRAG` or `MOUSE_MOTION` -> `Drags`; `wheel_keys` = `ALT_SCREEN` and `ALTERNATE_SCROLL`; `app_cursor` set only with `wheel_keys`
  - done: `cargo test --lib term::screen::tests::`

--- session cut: term -> core ---

- [ ] 4. Read and encode mouse reports
  - edit: `src/server/core/mouse.rs` (new), `src/server/core.rs` | read: `src/server/core.rs:1-15`, `src/server/core/keys.rs:266-288`
  - contract: `pub(super) struct Mouse { code: u16, col: u16, row: u16, release: bool }`, 0-based; `pub(super) enum Read { Report(Mouse, usize), Partial, Invalid(usize) }`; `pub(super) fn read(input: &[u8]) -> Read` for input starting `ESC[<`, `Partial` up to 32 bytes
  - contract: `Mouse::kind(self) -> Kind { Press(u8), Release, Drag, WheelUp, WheelDown, Other }`, ignoring modifier bits 4, 8, 16; 32 is motion, 64 wheel
  - contract: `Mouse::report(self, modes: MouseModes, col: u16, row: u16) -> Option<Vec<u8>>`; `None` for `Off`, `Drag` under `Clicks`, legacy past 223; legacy release has low bits 3
  - done: `cargo test --lib server::core::mouse::tests::`
- [ ] 5. Emit mouse actions and add browse mode to `Keys`
  - edit: `src/server/core/keys.rs`, `src/server/core.rs` | read: `src/server/core/keys.rs:16-215`, `src/server/core.rs:240-262`
  - contract: `Action::Mouse(Mouse)`, found in `feed` before the prefix and every mode, whichever of it and `PASTE_START` comes first; inside a paste it is text; `Partial` goes to `held`; `Prefix` and `Repeat` become `Normal`
  - contract: `Mode::Browse`: any key or paste first emits `Run(Scroll(Stop))`, sets `Normal`, then is read again
  - contract: `browse(&mut self) -> bool` enters it from any mode but `Scroll` and `Browse`, true if it did; `scrolling(&self) -> bool` for both; `stop_scrolling(&mut self)` -> `Normal`; `focus_lost` covers `Browse`. In core, ignore `Action::Mouse` for now
  - done: `cargo test --lib server::core::keys::tests::`
- [ ] 6. Focus on click and report to programs
  - edit: `src/layout.rs`, `src/server/core.rs` | read: `src/layout.rs:26-49,170-181,293-299`, `src/server/core.rs:85-108,139-172,186-196,209-220,233-283`
  - contract: `Workspace::pane_at(&self, col: u16, row: u16) -> Option<Placement>`; `None` on separators and dividers
  - contract: `State.grab: Option<Grab>`, `enum Grab { Report(PaneId), Select { pane: PaneId, from: (u16, u16), live: Option<bool> } }`; left press focuses, and if focus changes while `keys.scrolling()` first `Effect::Scroll { old, Stop }` and `focus_lost`
  - contract: reports are `Effect::Write` with coordinates local to the pane, clamped; drags and the release go to the grabbed pane; no grab if its placement moved; grab cleared on release, `Attach`, and when its pane closes or leaves the active workspace
  - done: `cargo test --lib server::core::tests::`
- [ ] 7. Scroll with the wheel and select by dragging (after: 1, 6)
  - edit: `src/server/core.rs` | read: `src/server/core.rs:85-108,139-172,233-283`
  - contract: wheel, first match: focused scrolled pane -> `Lines(±3)`; `reports` on -> report; `wheel_keys` -> 3 arrows (`ESC O A/B` if `app_cursor`, else `ESC [ A/B`); up -> focus, `browse()`, `Lines(3)`; down -> nothing
  - contract: first `Drag` of a `Select` sets `live = Some(keys.browse())` and sends `SelectFrom` then `SelectTo`; later ones `SelectTo`, unclamped. Release: `live` true -> `Scroll::Copy` and `stop_scrolling`; false -> `Yank`; no drag -> nothing
  - contract: `Command::Scroll(Stop | Copy)` drops a `Select` grab
  - done: `cargo test --lib server::core::tests::`

--- session cut: core -> render, config, client ---

- [ ] 8. Turn the host's mouse modes on by frame and off on leaving
  - edit: `src/server/render.rs`, `src/server/render/diff.rs`, `src/client/terminal.rs` | read: `src/server/render.rs:75-101`, `src/server/render/diff.rs:17-65`, `src/client/terminal.rs:14-18`
  - contract: `Frame.mouse: bool`; `MOUSE: [&[u8]; 2]` = `?1006l ?1002l` / `?1002h ?1006h`, written in `write_modes` like `APP_CURSOR`; `LEAVE` gains the off pair
  - done: `cargo test --lib -- render::diff::tests:: terminal::tests::`
- [ ] 9. Add the `mouse` option
  - edit: `src/config.rs`, `src/server/core.rs` | read: `src/config.rs:107-143,265-305`, `src/server/core.rs:16-37,590-602`
  - contract: `File.mouse: Option<bool>`, `Settings.mouse: bool`, default `true`
  - done: `cargo test --lib config::tests::`
- [ ] 10. Pass the option to the painter (after: 8, 9)
  - edit: `src/server/runtime.rs`, `src/server/render/worker.rs`, `src/server/render/painter.rs` | read: `src/server/runtime.rs:141-148`, `src/server/render/worker.rs:155-170,245-255`, `src/server/render/painter.rs:21-44,118-137`
  - contract: `run(messages, animation: Duration, mouse: bool)`, `Painter::new(animation: Duration, mouse: bool)`; `paint` sets `spare.mouse` on every frame
  - done: `cargo test --lib server::render::`
- [ ] 11. Test the whole path in a session
  - edit: `tests/session.rs` | read: `tests/session.rs:44-160,184-212`
  - contract: `Host` records its `PaneEvent::Mouse`; it is `Drags` with `sgr` while attached, off after detach, and never on with `mouse = false`; a typed `ESC[<64;1;1M` over long output shows earlier lines, and a key then returns to the prompt
  - done: `cargo test --test session`

## Fresh session
- [ ] 12. Write `docs/decisions/0019-mouse.md` from `git diff` + `PLAN.md`; update `docs/architecture.md:36-64,112,120-150`, link 0019 from 0014, 0017 and 0018, move this plan to `docs/plans/archive/mouse.md`
  - done: records shipped behavior and deviations from `PLAN.md`; the verify command in `CLAUDE.md` passes

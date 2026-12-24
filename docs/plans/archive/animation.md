Status: done 2026-12-24
# Animation
**Goal:** Slide the strip sideways when its view moves (focus, open, close, resize), skipping steps on slow clients. `animation = 150` in `config.toml`, in ms; 0 turns it off.
**ADR:** builds on [0005](../../decisions/0005-runtime-architecture.md), [0008](../../decisions/0008-render-frames.md) and [0010](../../decisions/0010-server-runtime.md); new 0016 in the last task.
## Decisions
- The render thread animates; layout and core jump to the final state at once — layout stays pure, core needs no clock, and input never waits for a slide.
- One offset for the whole strip, added to every `x` and shrinking to 0. Columns do not move separately, so they never overlap.
- The distance comes from an anchor pane, not from `Workspace::scroll`: closing a column to the left changes `scroll` while nothing on screen moves. The anchor is the old scene's focused pane if the new scene has it, else the new focused pane if the old scene had it.
- The offset is a function of time (ease-out cubic). The pacer's 8 ms interval and one unacked frame already drop steps, so a late client just sees a later position.
- A scene arriving mid-slide starts a new slide from the offset now shown.
- It jumps, without a slide, when the workspace or view size differs, no anchor exists, or a client attaches.
- `Scene` carries the whole strip, since panes leaving the view are still drawn. `Scene::shifted` culls it to what is in view, so off-screen panes are still never copied.
- Workspaces get an id: moving a column takes its pane along, so shared panes alone cannot tell a workspace switch from a scroll.
- `animation` lives in `Settings`; `runtime::start` hands it to render before `State::new`.
## Assumptions
- On by default at 150 ms; the range is 0 to 1000. Easing is fixed.
- Workspace switches, stack changes and width changes themselves stay instant; only the view's movement slides.
- A closed column vanishes at once, leaving a blank gap while the rest slides in. Columns right of a newly opened one jump by its width.
- PTYs are resized once, at the start, as today.
- ⚠ The cursor stays visible and moves with its pane. If that flickers on real terminals, hide it while sliding.
## Touches
- `src/server/render/slide.rs` (new)
- `src/layout.rs`, `src/layout/workspaces.rs`, `src/server/render.rs`, `src/server/render/{compose,painter,worker}.rs`, `src/server/{core,runtime}.rs`, `src/config.rs` (modify)
- `docs/decisions/0016-animation.md` (new), `docs/architecture.md`, `CLAUDE.md` (modify)
## Risks
- A slide repaints most cells up to about 19 times in 150 ms, and that byte cost was never measured (ADR 0008). Task 7 measures it.
- Tests in `runtime.rs` and `tests/session.rs` will run with the slide on, so a screen read once instead of polled may catch it midway.

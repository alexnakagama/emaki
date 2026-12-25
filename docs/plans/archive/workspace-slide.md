Status: done 2026-12-25
# Vertical workspace slide
**Goal:** Switching workspaces slides the panes up or down, so "above / below" is what the user sees. Bar, help and prompt stay still.
**ADR:** new 0027 (task 6). Reuses the timing of [0016](../../decisions/0016-animation.md); amends [0013](../../decisions/0013-workspaces.md).
## Decisions
- Only the render thread animates; `layout` and `core` switch at once — keeps the hard rules, and input never waits.
- Direction comes from comparing workspace ids: `Workspaces::tidy` only ever appends, so ids increase downwards. `Scene` is unchanged. Task 1 pins this with a test.
- The switch is detected in `paint`, against the workspace last painted, not in `set_scene` — `J` then `K` queued before one draw must not slide.
- The leaving side is a frozen copy of the last painted pane area (after any blend, before overlays) — works if that workspace is gone, and a switch mid-slide goes on from what is on screen.
- The arriving side is composed live. Its focused pane gives the key modes at once; the cursor is hidden until the slide ends.
- Always one view height, also for `1`-`9`. Cubic ease-out, new slide = full duration.
- Jump on attach, on a view size change, and with `animation = 0`.
- `animation` in `config.toml`: milliseconds, 0 to 1000, default 150, as before 0024.
- The hint of an empty workspace slides with it.
- Help wording and command names stay.
## Assumptions
- ⚠ Reversing mid-slide (`J`, `K`) slides the mixed picture away instead of running backwards. Simple, but judge it by eye.
- Moving a pane to another workspace slides too, including a lone pane, whose old workspace vanishes and whose bar number may not change.
- No divider is drawn at the seam between the two workspaces.
## Touches
- `src/server/render/slide.rs` (new), `src/server/render.rs`, `src/server/render/{compose,painter,worker}.rs` (modify)
- `src/layout/workspaces.rs`, `src/config.rs`, `src/server/core.rs`, `src/server/runtime.rs` (modify)
- `docs/architecture.md`, `docs/decisions/{0013,0016,0027}` (modify / new)
## Risks
- Each step repaints most of the screen: 0016 measured 176 KB per slide for plain text, 2.1 MB at worst, at 200x50. Measure again in task 6.
- Keeping the pane area costs one copy of the cells per paint, also when idle. If it shows in the measurement, swap buffers instead.

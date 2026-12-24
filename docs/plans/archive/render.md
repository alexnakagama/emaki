Status: done 2026-12-24
# Render: compositing and frame diffing (pure logic)

**Goal:** turn a layout and pane snapshots into one frame, and two frames into the terminal bytes between them. No threads, pacing or sockets.
**ADRs:** `docs/decisions/0005-runtime-architecture.md`, `0006-layout-behaviour.md`, `0007-term-handles.md`

## Decisions
- `layout` reports separator positions. `visible()` alone can't tell a separator at the view's edge from the end of the strip.
- Separators are `│`: green (`Indexed(2)`) beside the focused pane, grey (`Indexed(8)`) elsewhere.
- If a snapshot's size differs from its placement (resize in flight, 2-column clamp), copy the overlap and leave the rest blank.
- Half of a clipped wide character becomes a space that keeps its style.
- The first frame, or a new size, clears the screen and diffs against a blank frame. Equal frames produce no bytes.
- Each update is wrapped in synchronized output (`?2026`), hides the cursor while drawing, and ends with styles reset.
- After any non-ASCII cell, reposition the cursor explicitly, because host terminals disagree about character widths.
- No new dependencies.

## Assumptions
- ⚠ The host supports truecolor and styled underlines (`4:3`). Downgrading waits for client capabilities in `protocol`.
- Cursor shape and scroll-region optimisations are deferred.

## Risks
- Scrolling the viewport repaints most cells; the byte cost is not measured here.
- `cargo test <filter>` passes when nothing matches, so check that each run reports at least one test.

## Touches
- `src/layout.rs`, `src/lib.rs`, `src/term.rs`, `docs/architecture.md` (modify)
- `src/server.rs`, `src/server/render.rs`, `src/server/render/{compose,style,diff}.rs`, `src/term/testing.rs`, `docs/decisions/0008-render-frames.md` (new)

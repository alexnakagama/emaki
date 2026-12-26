# 0008: Render builds whole frames and sends their differences

Status: accepted (2026-12-24)

**Context.** [ADR 0005](0005-runtime-architecture.md) has render composite pane
snapshots and diff them against each client's last frame. It leaves open what a frame
holds and which bytes a difference becomes.

**Decision.** `server::render` is pure: no threads, pacing or sockets.

- A `Scene` is the layout copied out of a `Workspace`, so it can change threads.
  `layout` reports the separator columns, because `visible()` alone cannot tell a
  separator at the view's edge from the end of the strip.
- `compose` draws the whole view into a `Frame`. A pane without a snapshot, or the
  part of a placement its snapshot does not reach, is blank. A snapshot larger than
  its placement is cut.
- A wide character missing one of its two columns, through clipping or because the
  program erased it, becomes a space in the same style.
- Only the focused pane gives the cursor, and none if that position is clipped.
- Separators are `│`: green (`Indexed(2)`) beside the focused pane, grey
  (`Indexed(8)`) elsewhere.
- `diff` appends nothing for equal frames. Without a previous frame of the same size
  it clears the screen and diffs against a blank one.
- An update is wrapped in synchronized output (`?2026`), keeps the cursor hidden
  while drawing and ends with styles reset.
- A style is always written in full, starting from a reset.
- Host terminals disagree about character widths, so after any wide or non-ASCII
  cell the cursor is positioned explicitly.
- Control characters in a cell are never written through; the character becomes
  spaces.
- A round-trip test feeds the bytes to a real emulator (`term::testing::Host`) and
  compares its screen with the frame.

**Consequences.**

- The host is assumed to support truecolor and styled underlines (`4:3`).
  Downgrading waits for client capabilities in `protocol`.
- Cursor shape and scroll-region optimisations are deferred, so scrolling the
  viewport repaints most cells. That byte cost has not been measured. The cursor shape is
  settled in [0031](0031-cursor-shape.md).

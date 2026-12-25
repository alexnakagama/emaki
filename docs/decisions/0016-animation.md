# 0016: Animation

Status: superseded by [0024](0024-split-tree.md) (2026-12-25); its timing is reused by
[0027](0027-workspace-slide.md)

**Context.** When the view moved along the strip, the screen jumped, which hides where the
columns went. A slide must be optional, must not delay input, and must skip steps for a
client that cannot keep up. [ADR 0008](0008-render-frames.md) had not measured what
repainting a moving strip costs.

**Decision.**

- The render thread animates. `layout` and `core` go to the final state at once, so
  `layout` stays pure, the core needs no clock and input never waits for a slide. PTYs are
  resized once, at the start.
- One offset is added to every `x` of the strip and shrinks to 0. Columns do not move
  separately, so they never overlap.
- The distance is how far an anchor pane moved on screen: the pane focused before if it
  still exists, else the pane focused now if it existed before. The change of the scroll
  position would be wrong: closing a column to the left changes it while nothing on screen
  may move.
- The offset is a function of time, easing out as a cubic. The pacer's 8 ms interval and
  its one unacknowledged frame ([ADR 0010](0010-server-runtime.md)) already drop steps: a
  late client is sent a later position.
- A scene that arrives during a slide starts a new one, with the full duration, from the
  offset last shown.
- The strip jumps when the workspace or the view size differs, when there is no anchor, and
  when a client attaches.
- A `Scene` holds the whole strip, since panes leaving the view are still drawn.
  `Scene::shifted` keeps what is in view, so panes out of view are still never copied.
- A workspace has an id. Moving a column to another workspace takes its pane along, so the
  panes alone cannot tell a switch of workspace from a scroll.
- `animation` in `config.toml` is the duration in milliseconds, 0 to 1000, by default 150.
  0 turns it off. The easing is fixed.

**Measured.** A release build on Linux in a PTY of 200x50, with full-width columns and a
slide of 150 ms. A slide took 17 frames over about 138 ms, ending when the offset rounds to
0.

| Panes show                      | Per frame, mean / max | Per slide | A jump |
|---------------------------------|-----------------------|-----------|--------|
| 20 short lines                  | 1.6 / 1.9 KB          | 28 KB     | 0.2 KB |
| A full screen of plain text     | 10 / 11 KB            | 176 KB    | 10 KB  |
| A new 256-colour in every cell  | 123 / 132 KB          | 2.1 MB    | 130 KB |

This is affordable for local use, the main case. Over a slow link the pacer sends fewer
frames, and `animation = 0` sends one.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- Only the view's movement slides. Switching workspaces, changes within a stack and changes
  of width happen at once, though a change of width that scrolls the view slides.
- A closed column vanishes at once, leaving a blank gap while the rest slides in. Columns
  right of a newly opened one jump by its width.
- The core now asks for a draw when only something out of view changed, as the scene holds
  it. The diff then finds nothing to send.
- The cursor stays visible and moves with its pane, hidden only while each frame is
  written. Whether this flickers was not checked by eye on a real terminal; if it does,
  hide the cursor during a slide.

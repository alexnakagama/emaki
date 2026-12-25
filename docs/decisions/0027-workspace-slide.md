# 0027: Vertical workspace slide

Status: accepted (2026-12-25); amends [0013](0013-workspaces.md)

**Context.** Workspaces are arranged above and below each other, but switching jumped, so
the direction could not be seen. The strip's slide ([0016](0016-animation.md)) went away
with the strip ([0024](0024-split-tree.md)). Its timing still fits.

**Decision.** Switching workspaces slides the pane area up or down. The bar, help and search
prompt stay still.

- Only the render thread animates. `layout` and `core` switch at once, so input never waits.
- The direction comes from the workspace ids. Workspaces are only ever added at the end, so
  ids increase downwards, and `Scene` needs nothing new.
- The switch is found when painting, by comparing with the workspace painted last. `J` then
  `K` before one draw therefore does not slide.
- The leaving side is a frozen copy of the pane area last on screen, so it works when that
  workspace is gone. A switch during a slide starts from the picture shown.
- The arriving side is composed live. Its focused pane gives the key modes at once, and the
  cursor is hidden until the slide ends.
- The distance is always one view height, also for `1` to `9`. The offset eases out as a
  cubic over the full duration.
- The screen jumps when a client attaches, when the view size changes and with
  `animation = 0`.
- The hint of an empty workspace slides with it.
- `animation` in `config.toml` is the duration in milliseconds, 0 to 1000, by default 150,
  as in 0016.

**Measured.** A release build on Linux in a PTY of 200x50, with one pane in each of two
workspaces, a status bar and a slide of 150 ms. Means of 10 switches. A slide sent 15 frames
over about 120 to 140 ms.

| Panes show                      | Per frame, mean / max | Per slide | A jump |
|---------------------------------|-----------------------|-----------|--------|
| 20 short lines                  | 1.7 / 2.2 KB          | 26 KB     | 1.4 KB |
| A full screen of plain text     | 12 / 13 KB            | 186 KB    | 14 KB  |
| A new 256-colour in every cell  | 121 / 130 KB          | 1.8 MB    | 130 KB |

This is close to what 0016 measured, and affordable for local use. Over a slow link the
pacer sends fewer frames, and `animation = 0` sends one.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- The painter copies the pane area on every paint, also when nothing slides, to have it for
  the next switch. The CPU time this takes was not measured.
- Reversing during a slide slides the mixed picture away instead of running backwards.
- Moving a pane to another workspace slides too, even when the bar's number stays the same.
- No line is drawn where the two workspaces meet.
- How the slide looks, reversing included, was not checked by eye on a real terminal.

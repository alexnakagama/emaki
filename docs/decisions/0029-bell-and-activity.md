# 0029: Bell and activity marks

Status: accepted (2026-12-25); amends [0020](0020-visible-ui.md)

**Context.** Bells were dropped, and nothing told that a pane out of sight had printed
anything, so finding out meant visiting each one.

**Decision.** The status bar marks panes and workspaces, and a bell reaches the host terminal.

- A pane has at most one mark, held by the core: a bell, or else activity.
- Activity counts only for a pane that is not on screen, being in another workspace or behind
  a zoom. Showing the pane clears it.
- A bell marks any pane but the focused one of the workspace on screen, visible ones too, and
  only focusing the pane clears it.
- A workspace in the bar shows the highest mark of its panes. The active one shows none, as
  its panes are listed beside it.
- The mark follows the number, `2!` for a bell and `2*` for activity, so it stays in every
  narrow form of the bar. Both are ASCII, as `•` has an ambiguous width.
- A bell item takes a new theme colour, `alert` (default yellow), and an activity item
  `bar-text` instead of `muted`. An active item stays a filled badge and keeps its mark.
- Every pane's bell, the focused one's too, goes to the client with the next frame, after
  what was painted and at most one per frame. Without a client it is dropped, but the mark
  stays.
- `bell = false` stops passing bells to the host, and `activity = false` stops marking
  output. Bell marks cannot be turned off.
- Output is reported through a one-shot flag in the pane, which the core arms when the pane
  goes out of sight. The `Dirty` flag cannot serve: it stays set until a copy, so a pane
  flooding as you leave it would never report again.
- A bell is latched the same way until the core has handled it, so a flood of bells queues at
  most one message per pane.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- Activity is on by default, so a clock or a spinner out of sight keeps its mark lit.
- Attaching at another size resizes panes in every workspace, and a shell that redraws its
  prompt is then marked. The core has no clock to tell this from other output.
- With `status-bar = false` there are no marks, only the host's bell.
- A bell from the focused pane while detached leaves no mark: attaching shows that pane.
- There is no key to jump to the next marked pane, no setting per pane and no alert on
  silence.

# 0036: Focus events

Status: accepted (2026-12-26)

**Context.** A program that sets `?1004` expects `CSI I` when it gains the focus and `CSI O`
when it loses it, and editors use this to reload changed files. The host terminal knows only
its own window's focus, not which pane has it.

**Decision.** Extends [ADR 0018](0018-host-modes.md).

- A pane has the focus if it is the active workspace's focused one and any client's terminal
  has the focus. Any, not the active client's: moving between two windows on one session types
  nothing, so it changes no active client. So focus moves, workspace switches, attaching,
  detaching and the host window's focus are all told.
- The host's `?1004` is always on, like `?2004`, not mirrored from the pane. Render turns it
  on with each full frame, and the client turns it off on leaving.
- The runtime takes `CSI I` and `CSI O` out of a client's input beside the colour replies,
  before the core sees it: a report must not activate its client or reach a pane as typing.
  It sends the core `Event::HostFocus` when "any client has the focus" changes.
- A client counts as focused from attaching until its terminal says otherwise, so a host
  without `?1004` works.
- The core compares the focus after every action, not once per event, so `Ctrl-b l x` in one
  read sends `CSI I` before `x`, and a click is preceded by the report it causes.
- The core does not know the mode. `PaneInput` reads it from an `AtomicBool` that
  `PaneScreen::snapshot` refreshes, as for bracketed paste.
- `PaneInput` holds a report back during a marked paste, which it would otherwise land in,
  and sends only the latest after the paste.
- Setting `?1004` sends nothing by itself; the program hears of the next change.
- Scroll mode, search, help and zoom do not take the focus from the pane. There is no config
  option.
- Rejected: writing reports from the render thread, which could read the live mode but could
  put a report inside a paste.

**Deviations from the plan.** None.

**Consequences.**

- The mode is as old as the pane's last snapshot, and panes off screen take none. If a
  program ends or clears the mode out of sight, the shell may be sent one stray report on
  return. If it sets the mode out of sight, the first `CSI I` is missed.
- A report cut across reads is not reassembled, as for split keys in
  [ADR 0009](0009-core-behaviour.md): holding `ESC [` would swallow Alt-[.
- Of the reports in one read only the last counts, and it is applied before the rest of that
  read.
- A focus change undone during a paste still sends its latest report, so a program may be
  told twice in a row that it has the focus.
- A paste whose text contains a raw `CSI I` or `CSI O` loses it, as with colour replies, and
  it counts as a report.
- A client attached from a window without the focus counts as focused until that window next
  reports.

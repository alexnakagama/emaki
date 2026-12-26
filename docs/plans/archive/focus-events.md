Status: done 2026-12-26
# Focus events

**Goal:** A program that sets `?1004` is sent `CSI I` when its pane gains the focus and
`CSI O` when it loses it, through focus moves, workspace switches, attaching, detaching and
the host window's own focus.   **ADR:** 0036, written last

## Decisions
- A pane has the focus if it is the active workspace's focused one and any client's terminal
  has the focus. Any, not the active client: moving between two windows on one session types
  nothing, so it changes no active client.
- The runtime takes `CSI I` and `CSI O` out of input beside the colour replies, before
  `Core::input`: a report must not activate its client or reach a pane as typing.
- The core compares focus after every action, not once per event, so `Ctrl-b l x` in one read
  sends `CSI I` before `x`.
- The core does not know the mode. `PaneInput` reads it from an atomic, as for bracketed paste.
- `PaneInput` holds a report back during a marked paste, else it would land in the pasted text.
- The host's `?1004` is always on, like `?2004`, not mirrored from the pane.
- Rejected: writing reports from the render thread, which could read the live mode but could
  put a report inside a paste.

## Assumptions
- A client counts as focused from attaching until its terminal says otherwise, so hosts
  without `?1004` work.
- Setting `?1004` sends nothing by itself; the program hears of the next change.
- Scroll mode, search, help and zoom do not take the focus from the pane.
- No config option.
- ⚠ A report cut across reads is not reassembled, as for keys (`src/server/core/keys.rs:4`):
  holding `ESC [` would swallow Alt-[.

## Touches
- `src/term/{listener,screen,pane}.rs`, `src/server/{core,host,runtime}.rs`,
  `src/server/render/diff.rs`, `src/client/terminal.rs`, `tests/session.rs` (modify)
- `docs/architecture.md` (modify), `docs/decisions/0036-focus-events.md` (new)

## Risks
- ⚠ The mode is as old as the pane's last snapshot, and panes off screen take none. If a
  program ends or clears the mode out of sight, the shell may be sent one stray report on
  return; if it sets the mode there, the first `CSI I` is missed. Record it in the ADR.
- A paste whose text contains a raw `CSI I` or `CSI O` loses it, as with colour replies.

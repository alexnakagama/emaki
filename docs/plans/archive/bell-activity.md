Status: done 2026-12-25

# Bells and activity marks
**Goal:** the bar marks panes and workspaces that rang the bell or printed output while out of sight, and a bell reaches the host terminal.
**ADR:** new 0029 (task 8); amends [0020](../../decisions/0020-visible-ui.md), which says bells are dropped.
## Decisions
- `Mark { Activity, Bell }`, one per pane, held in `core::State`; a bell outranks activity.
- Activity counts only for a pane that is not on screen: in another workspace, or behind a zoom. Showing the pane clears it.
- A bell marks any pane but the focused one of the active workspace, and only focusing the pane there clears it.
- A workspace in the bar shows the highest mark of its panes. The active one shows none, since its panes are listed beside it.
- The mark follows the number, `2!` for a bell and `2*` for activity, so it survives every narrow form of the bar. ASCII, as `•` has an ambiguous width.
- Bell items take a new theme colour `alert` (default yellow), activity items `bar-text` instead of `muted`.
- Activity has its own one-shot flag in the pane, armed by the core when the pane goes out of sight. `Dirty` cannot serve: it stays set until a copy, so a pane flooding as you leave would never report again.
- A bell is latched the same way until the core has handled it, so `yes $'\a'` queues at most one message per pane.
- Bells from every pane, focused or not, go to the host with the next frame, at most one per frame. Without a client they are dropped, but the mark stays.
- Config: `bell = true` (forward to the host) and `activity = true` (mark output). Bell marks are always on.
## Assumptions
- ⚠ Activity is on by default. A clock or spinner in another workspace keeps its mark lit; `activity = false` is the way out.
- With `status-bar = false` there are no marks, only the host bell.
- A bell from the focused pane while detached leaves no mark: attaching shows that pane.
- No key to jump to the next marked pane, no per-pane setting, no silence alert.
## Touches
- `src/term.rs`, `src/term/{listener,pane}.rs`, `src/layout/workspaces.rs` (modify)
- `src/server/{core,runtime,render}.rs`, `src/server/render/{bar,theme,worker,compose,painter}.rs`, `src/config.rs` (modify)
- `tests/session.rs`, `docs/architecture.md`, `docs/decisions/0029-bell-and-activity.md` (new)
## Risks
- Attaching at another size resizes panes in every workspace, and shells that redraw their prompt will then be marked active. The core has no clock to tell this from real output; record it in the ADR.
- `Effect::Watch` would change the exact effect lists many core tests assert, so their `settings()` helper turns activity off.

Status: done 2026-12-25

# Mouse support
**Goal:** Click focuses, the wheel scrolls history, dragging copies, and programs that ask for the mouse get it.   **ADR:** new 0019 in the last task; closes what [0014](../../decisions/0014-scrollback.md), [0017](../../decisions/0017-select-and-copy.md) and [0018](../../decisions/0018-host-modes.md) leave out.
## Decisions
- On by default, `mouse = false` turns it off (user) — the host's own selection needs Shift while it is on.
- The core decides what an event does, from modes that `PaneScreen::snapshot` sends as `PaneEvent::Mouse` when they change — unlike 0018's `AtomicBool`, because `update` must choose between reporting and scrolling and stay pure.
- The wheel opens `Mode::Browse`, not `Mode::Scroll`: the next key returns to live output and is then handled as usual (user). Keyboard scroll mode is unchanged.
- Releasing a drag copies and clears. The view stays if the pane was already scrolled, else it goes live (user).
- A click that moves the view only focuses: no report, no drag. Otherwise the pane slides under the pointer and a small hand movement selects or drags.
- While the focused pane is scrolled its mouse events are ours, never reported.
- Wheel on the alternate screen of a program without mouse sends 3 arrow keys (`?1007`, on by default in the backend), so `less` and `man` scroll.
- The wheel focuses a pane only when it scrolls its history; reports and arrows go to the pane under the pointer without focusing it.
- Render turns `?1002` and `?1006` on with each full frame, like `?2004`; the client turns them off in `LEAVE`. The protocol `VERSION` stays 1.
- A partial `ESC[<…` is held for the next read: only a mouse report starts so, and its end always follows, so no timer is needed.
## Assumptions
- ⚠ Hover (`?1003`) is not mirrored: programs asking for it get clicks and drags only.
- ⚠ Dragging past a pane's top or bottom scrolls one line per motion event; holding still does not, as the core has no clock.
- Wheel step is 3 lines, not configurable. Middle, right and horizontal-wheel events only reach programs that ask.
- Mouse input cancels a prefix or a repeat, as a paste does. Hits use the final scene, not the sliding one.
- `?1005` programs get the legacy encoding; legacy reports past column or row 223 are dropped.
- Out of scope: double-click words, resizing by dragging a separator, wheel over the strip.
## Touches
- `src/server/core/mouse.rs` (new)
- `src/term.rs`, `src/term/{listener,screen}.rs`, `src/layout.rs`, `src/server/core.rs`, `src/server/core/keys.rs`, `src/server/runtime.rs` (modify)
- `src/server/render.rs`, `src/server/render/{diff,painter,worker}.rs`, `src/client/terminal.rs`, `src/config.rs`, `tests/session.rs` (modify)
## Risks
- `Keys::feed` reads a whole batch before the core acts, so a key in the same read as the wheel tick that starts browsing is handled as live input.
- A report split inside `ESC[` itself is still read as keys, the limit of 0009.
- Mouse modes are as old as the pane's last snapshot.
- A client lost mid-drag leaves a reporting program without its release.

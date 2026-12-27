Status: done 2026-12-27
# Rerun a finished pane
**Goal:** a key, or `emaki run <session> rerun`, runs a finished kept pane's program again in the same pane, with the same arguments, start directory, place and size.
**ADR:** new 0047; settles the "later feature" of [0046](../../decisions/0046-keep-panes.md).
## Decisions
- New command `rerun`, on `a` ("again") after the prefix, scriptable, not repeating. A bare key in the finished pane is rejected: one letter typed just as a program ends would run it again, which for a deploy is worse than Enter's lost output.
- It acts only on a focused pane in `State.ended`. Otherwise a key does nothing and the CLI gets an error. A running program is never killed.
- The `PaneId` is reused, so layout, zoom and the pane's given name stay without a `layout` change. It is safe because `PaneEnded` is the last event of the old program's thread, and a rerun needs it to have been handled.
- The core clears `ended` when it asks, not on success: a fast program's `PaneEnded` could overtake a "started" message.
- If it cannot start, the pane stays with its old output, its status becomes `not started`, and a notice says why. `PaneExited` is not used there, as it would close the pane.
- The runtime remembers command and start directory per kept pane (`kept`, replacing `kept_dirs`); the core stays without them.
- The new program gets a fresh screen: `RenderMsg::Open` already replaces the old one.
- No protocol change: commands travel by name.
## Assumptions
- ⚠ The old output and its history are gone after a rerun, as in tmux's `respawn-pane`.
- ⚠ `a` is free among the defaults; a user's own binding of it wins, and the notice then names no key.
- It starts in the directory the program first started in, with the session's environment.
- The program's own title is dropped; a name given with `rename-pane` stays.
## Touches
- `src/server/runtime.rs`, `src/server/core.rs`, `src/server/core/bindings.rs`, `tests/session.rs` (modify)
- `docs/architecture.md` (modify), `docs/decisions/0047-rerun-pane.md` (new)
## Risks
- `told_focus` still names the pane, so without a reset the new program never hears that it has the focus.
- The help is at its limit of 20 lines (`bindings.rs:754`), so `rerun` must share the line of `close`.

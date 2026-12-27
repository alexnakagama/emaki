# 0047: Run a finished pane's program again

Status: accepted (2026-12-27); adds the "later feature" of [0046](0046-keep-panes.md)

**Context.** A kept pane whose program ended could only be closed. Running `cargo test` again
meant closing the pane, opening another and putting it back in place.

**Decision.** `rerun`, on `a` ("again") after the prefix, runs the program of the focused
finished pane again in that pane, with the same arguments, start directory, place and size.

- A bare key in the finished pane was rejected: one letter typed just as a program ends would
  run it again, which for a deploy is worse than Enter's lost output.
- It acts only on a focused pane whose program has ended, and never kills a running one.
  Otherwise the key does nothing, and `emaki run <session> rerun` gets an error. It takes no
  program, and the key does not repeat.
- The `PaneId` is reused, so layout, zoom and a name given with `rename-pane` stay. The
  program's own title is dropped. Reuse is safe because `PaneEnded` is the last event of the
  old program's thread, and a rerun needs it to have been handled.
- The core forgets that the program ended when it asks for the rerun, not once it has started:
  a fast program's end could otherwise overtake the news of its start.
- It also leaves scroll mode, and tells the new program that it has the focus.
- The runtime remembers the command and start directory of each kept pane. The core holds
  neither.
- The program starts in the directory it first started in, with the session's environment.
- If it cannot be started, the pane stays with its old output, its status becomes
  `not started` and a notice says why. It can be tried again.
- The notice of a finished pane names the key on a second line, unless `rerun` is unbound. A
  user's own binding of `a` wins over the default.
- The help has no line to spare, so `rerun` shares that of `close`.
- The protocol is unchanged, as commands travel by name.

**Consequences.**

- The old output and its history are gone after a rerun, as with tmux's `respawn-pane`.
- A session that is still running an older binary refuses `rerun` as an unknown command.

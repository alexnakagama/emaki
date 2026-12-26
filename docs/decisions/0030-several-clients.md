# 0030: Several clients on one session

Status: accepted (2026-12-25); amends [0010](0010-server-runtime.md) and
[0011](0011-client-and-socket.md)

**Context.** A new client replaced the one before, so a session could not be watched or used
from two terminals at once.

**Decision.** Attaching joins the clients already there, and all show the same view.
`emaki -d [<session>]`, or `--detach-others`, detaches them first.

- There is one view: the core's state, key mode and scene stay single. Only the runtime and
  render know of several clients.
- The runtime keeps the clients in order of activity, and the last one is the active one,
  whose terminal size the view has. Input or attaching makes a client active. A window
  resize does not: the size is kept for when that client is active.
- Input is applied first and the view fitted after, so a click lands on what that client was
  shown.
- While a paste or a mouse report is incomplete, input from others is held until it ends or
  its sender leaves. Mixed in, the rest of the paste would run as typed keys.
- A client joining at such a moment does not become active, as `Event::Attach` ends the
  paste. With `-d` it takes over at once and ends it.
- When the active client leaves, the next most recent takes over through `Event::Attach`,
  which ends its paste and mouse grab.
- Render composes one frame per tick, then crops or pads it to each client's size from the
  top left and diffs it against what that client shows. Each has its own pacer, so one that
  is slow to ack delays no other.
- Copied text goes to the active client only, so a watcher's clipboard is left alone. A bell
  goes to all.
- The prefix detach key detaches only the client that typed it.
- The takeover choice is a field of `Hello`, so the protocol is at version 3.

**Deviations from the plan.** None in behaviour. Held input is applied oldest first, except
that while more input is incomplete only the active client's is, so that what one client
sent stays in order.

**Consequences.**

- A smaller client that is not active sees only the top left of the view, and may miss the
  bar and the cursor until it types.
- Typing in turn on terminals of different sizes resizes the panes each time: programs
  redraw, and panes out of sight may be marked for it
  ([0029](0029-bell-and-activity.md)).
- A client that stalls mid-paste holds the others' input until it disconnects. `emaki -d`
  is the way out.
- A client taken over prints `[detached]`, without a reason.
- Nothing shows how many clients are attached, and there is no read-only client or limit.
- A server started before this change refuses the new client. End its session with the old
  binary, or from inside.

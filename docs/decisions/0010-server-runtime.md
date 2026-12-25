# 0010: The server runtime behind an in-memory client

Status: accepted (2026-12-24)

**Context.** [ADR 0005](0005-runtime-architecture.md) picks the threads and frame pacing,
and [ADR 0009](0009-core-behaviour.md) the core's effects. Neither says who holds a
pane's handles, how a client attaches or how the session ends. There is no socket yet.

**Decision.** `server::runtime::start` runs a core and a render thread, joined by
`std::sync::mpsc` channels, and `Server::attach` returns an in-memory `Client`.

- Core keeps each `PaneInput` and render each `PaneScreen`. `Dirty` goes from the pane
  to render, and `Exited` to core, which drops both handles.
- Only render sends to a client, so `Detached` and `Exited` follow all earlier frames.
- There is one client. A new attach replaces it, and ids make core and render ignore
  late messages from the old one. Acks go straight to render.
- On attach, core applies the client's size before render sends a full frame.
- Render copies a changed pane only when it is in view and a frame is due. With no
  client it copies nothing.
- Pacing is a pure `Pacer` that is given the time, so its tests never sleep.
- Dropping `Server` ends the session and dropping `Client` detaches. A program that
  cannot be started counts as one that exited.

**Deviations from the plan.**

- Core also tells render to exit when core is dropped, so a panic in core ends the
  session. Panes and `Server` hold senders too, so render would not notice by itself.
- `ClientId`'s field is visible to all of `server`, for the runtime to make ids.

**Consequences.**

- A client that never acks gets no more frames until it detaches or is replaced.
- Panes are spawned on the core thread, so opening one briefly delays input.
- A panic in render disconnects the client, but core only stops when it next has
  something to send to render.
- Every pane uses the same `PaneOptions`. Titles and bells are dropped, and pane modes
  are not yet mirrored to the host terminal
  (cursor and keypad modes are since [0018](0018-host-modes.md)).

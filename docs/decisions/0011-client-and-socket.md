# 0011: The client, the socket and the protocol

Status: accepted (2026-12-24). [ADR 0026](0026-named-sessions.md) adds named sessions, each
with its own directory and server.

**Context.** [ADR 0010](0010-server-runtime.md) attaches a client in memory. A real one
is another process, which has to find the server or start it, speak to it over a socket
and give the terminal back however it stops.

**Decision.**

- A message is a `u32` little-endian payload length, a `u8` tag and the payload, at most
  16 MiB. It is encoded by hand: there are too few messages to need serde.
- The server sends its version first and the client's `Hello` carries its own. On a
  mismatch the client reports it and the server closes the connection.
- The socket is in `$XDG_RUNTIME_DIR/emaki/`, else `emaki-<uid>/` in `$TMPDIR` or `/tmp`.
  Relative values are ignored. The directory is made 0700, and refused if it is not a
  directory (so not a symlink) or is another user's.
- The server holds a file lock for its lifetime. Two clients starting at once get one
  server, and whoever holds the lock may remove a stale socket.
- The client starts `emaki server <cols> <rows>`, which is not in the usage and calls
  `setsid` itself: no fork and no `unsafe`. Its errors go to `server.log` beside the
  socket. The client retries for 5 s, starting another server if one has exited.
- Each connection has a writer and a reader thread, so a slow client blocks neither core
  nor render. A greeting or a write that takes 5 s ends the connection.
- The client has no state beyond the connection. It writes each frame and then acks it.
  Its stdin and signal threads share the socket behind a mutex.
- SIGWINCH sends the new size. SIGTERM, SIGHUP, SIGINT and the end of stdin detach. A
  drop guard and a panic hook restore the terminal.
- Panes get `EMAKI=<socket>`. The client refuses to run when it is set and not empty,
  since attaching there would draw the session into itself.
- `signal-hook` becomes a direct dependency for the signals.

**Deviations from the plan.**

- `rustix` gains `event` as well as `process`, to `poll` for the end of the session while
  accepting. Its `pty` feature is a dev-dependency, for the terminal tests.
- `setsid` is called by the `server` arm of `main`, not by `daemon::run`, so that tests
  can run the server in their own process.
- A terminal that reports a size of 0x0 is treated as 80x24.

**Consequences.**

- There is one session per user, without a name, and a new client replaces the old one.
- Later panes get the environment of the client that started the server, not of the one
  attached. Their directory is that of the focused pane, or the server's if there is none
  ([ADR 0022](0022-pane-directory.md)).
- After an upgrade, an old server refuses the new client until its session ends.
- A killed server leaves its socket behind, which the next one removes.
- `server.log` is only appended to.
- Terminal capabilities ([ADR 0005](0005-runtime-architecture.md)) and pane modes are
  not passed between client and server yet.
- macOS is untested: `setsid`, the length of the socket's path and PTY behaviour.
- TODO(verify): shrinking and restoring the window within one frame may leave gaps, as
  `diff` clears only when the size differs.

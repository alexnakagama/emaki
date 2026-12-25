# 0026: Named sessions

Status: accepted (2026-12-25)

**Context.** There was one session per user, without a name
([0011](0011-client-and-socket.md)), so unrelated work could not be kept apart.

**Decision.**

| Command               | Does                                                   |
|-----------------------|--------------------------------------------------------|
| `emaki`               | attaches to the session `main`, starting it if needed |
| `emaki <name>`        | attaches to `<name>`, starting it if needed            |
| `emaki ls`            | lists the running sessions, one per line, sorted       |
| `emaki kill <name>`   | ends a session                                         |

- Each session is its own server process, with its own directory `<runtime_dir>/<name>/`
  holding `socket`, `lock` and `server.log`. The daemon and the core stay as they were, and
  a crash ends one session. One server for all would need session routing in core, render
  and protocol.
- `main` is an ordinary name: `emaki` and `emaki main` are the same.
- A name is 1 to 32 of `[A-Za-z0-9_-]`, does not start with `-`, and is not `ls`, `kill`
  or `server`. It is safe as a path component and as an argument, and keeps the socket's
  path within macOS's 104 bytes. An invalid one exits with 2.
- The client starts `emaki server <name> <cols> <rows>`.
- A session is running if its socket accepts a connection. `ls` and `kill` never start a
  server, read the config or create a session directory.
- The protocol is at version 2. `ClientMsg::Kill` may take the place of `Hello`, so that
  ending a session does not attach to it and replace its client, which is told that the
  session has exited. `kill` returns once the socket takes no more connections, and gives
  up after 5 s.
- The bar shows the name before the workspaces, except for `main`, so the default bar is as
  before. It reaches the core as `Settings.session`, which is not a config key. A narrow bar
  drops the name last, and the key hints after the prefix hide it.
- On leaving, `main` prints `[detached]` or `[exited]`, and the others `[detached: work]` or
  `[exited: work]`.
- There is no switching from inside emaki, and attaching inside a pane is still refused.
  `ls` and `kill` work there.

**Deviations from the plan.** None in behaviour. `Effect` now expects
`clippy::large_enum_variant`, as the name tipped `Draw(Scene)` over its limit.

**Consequences.**

- A server from before this change listens on `<runtime_dir>/socket`, where the new client
  never looks, so its session cannot be reached. End it before upgrading.
- `kill` refuses a server of another protocol version, though `ls` lists it.
- An ended session's directory stays, with its log and lock: removing a lock file would
  race with a starting server.
- macOS is still untested, including the length of the socket's path.

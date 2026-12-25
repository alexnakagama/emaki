Status: done 2026-12-25

# Named sessions
**Goal:** Run several independent sessions by name: `emaki [<name>]` attaches or creates, `emaki ls` lists, `emaki kill <name>` ends one.
**ADR:** [0026](../../decisions/0026-named-sessions.md); extends [0011](../../decisions/0011-client-and-socket.md)
## Decisions
- One server process per session, each with its own directory `<runtime_dir>/<name>/` holding `socket`, `lock` and `server.log` — `daemon::run` and the core stay as they are, and a crash ends one session. Rejected: one server for all, which needs session routing in core, render and protocol.
- Plain `emaki` means the session `main`; it is an ordinary name, also reachable as `emaki main`.
- Names: 1–32 of `[A-Za-z0-9_-]`, not starting with `-`, and not `ls`, `kill` or `server` — safe as a path component and an argument, and short enough for macOS's 104-byte socket path.
- A session is live if its socket accepts a connection. `ls` and `kill` never start a server, read the config or create a session directory.
- `ClientMsg::Kill` takes the place of `Hello` as the first message; `VERSION` becomes 2. The killer returns once the socket stops accepting, so `kill x && ls` is right.
- The name reaches the bar through `Settings.session`, `None` for `main`, so the default bar is unchanged.
- No switching from inside emaki; attaching inside a pane is still refused. `ls` and `kill` work there.
## Assumptions
- ⚠ A server from before the upgrade listens on `<runtime_dir>/socket`, which the new client never looks at: its session becomes unreachable. End it before upgrading; no migration.
- `ls` prints one name per line, sorted, and nothing with exit 0 when there are none.
- An ended session's directory stays, with its log and lock: removing a lock file races with a starting server.
- `[detached]` and `[exited]` stay for `main`; others print `[detached: work]` and `[exited: work]`.
## Touches
- `src/protocol/name.rs`, `src/client/control.rs` (new)
- `src/protocol.rs`, `src/protocol/dir.rs`, `src/client.rs`, `src/client/connect.rs`, `src/main.rs`, `src/config.rs` (modify)
- `src/server/{runtime,socket,core,render}.rs`, `src/server/render/{bar,compose}.rs`, `tests/session.rs` (modify)
## Risks
- Every test in `tests/session.rs` finds the server through `Runtime::socket`; until task 5 its cleanup misses servers, so don't run that suite between tasks 4 and 5.
- macOS stays untested, including the socket path length.

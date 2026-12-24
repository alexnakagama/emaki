Status: done 2026-12-24

# Client, socket and protocol

**Goal:** `emaki` attaches to the background session, starting it first if needed. `Ctrl-b d` detaches, and running `emaki` again reattaches.
**ADRs:** 0001, 0005 (protocol), 0009, 0010.

## Decisions
- Hand-written encoding: `u32` LE length, `u8` tag, payload, at most 16 MiB. Few message types, so no serde.
- The server sends its version first and the client's `Hello` carries its own. A mismatch is a clear error, not a hang.
- Socket in `$XDG_RUNTIME_DIR/emaki/`, else `$TMPDIR` or `/tmp` plus `emaki-<uid>/`. The directory is 0700, and refused if it is a symlink or another user's.
- The server holds a file lock (`File::try_lock`) for its lifetime, so two clients starting at once get one server, and a stale socket is safe to remove.
- The client starts `emaki server <cols> <rows>` (hidden), which calls `setsid` itself: no fork and no `unsafe`. Its stderr goes to `server.log` in that directory.
- Each connection has a reader and a writer thread, so a slow client never blocks core or render.
- Panes get `EMAKI=<socket>`, and `emaki` refuses to run inside one: attaching there would draw the session into itself.
- `signal-hook` 0.4 becomes a direct dependency (already locked) for SIGWINCH, SIGTERM, SIGHUP and SIGINT. `rustix` gains `process`.

## Assumptions
- ⚠ One session per user, and a new client replaces the old one (ADR 0010). No session names.
- ⚠ The server keeps the environment and directory of the client that started it, for all later panes.
- ⚠ After an upgrade, an old server refuses the new client until its session ends.
- Pane modes and ADR 0005's terminal capabilities wait for a later plan.

## Touches
- `src/protocol.rs`, `src/protocol/dir.rs`, `src/server/{socket,daemon}.rs` (new)
- `src/client.rs`, `src/client/{terminal,connect}.rs`, `tests/session.rs` (new)
- `src/server/runtime.rs`, `src/server.rs`, `src/lib.rs`, `src/main.rs`, `Cargo.toml` (modify)
- `docs/decisions/0011-client-and-socket.md` (new), `docs/architecture.md`, `CLAUDE.md` (modify)

## Risks
- Shrinking and restoring the window within one frame can leave gaps: `diff` clears only when the size differs (`src/server/render/diff.rs:19-37`). Check by hand.
- macOS is untested: `setsid`, socket path length and PTY behaviour.

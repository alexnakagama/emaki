# 0022: New panes keep the focused pane's directory

Status: accepted (2026-12-25)

**Context.** Every later pane started in the directory of the server, which is that of the
client that started it ([0011](0011-client-and-socket.md)), however far the shells had
moved since.

**Decision.**

- A pane opened with `open` or `open-below` starts in the directory of the pane that was
  focused. This is always on, with no setting.
- `Effect::Spawn` names that pane (`from`), not a path. The core stays pure, and the runtime
  looks the directory up when it carries the effect out.
- `PaneInput` keeps the child's process id and has `cwd()`. It never locks a terminal, so
  the core thread may call it.
- The directory is that of the terminal's foreground process group, else of the pane's own
  child. This follows nested shells, and still works when the foreground process cannot be
  read, as under `sudo`.
- The group is found by process id (`tpgid`), not by `tcgetpgrp` on a duplicate of the
  master descriptor, which would keep the PTY open after its owner drops it.
- Linux reads `/proc`. macOS calls `proc_pidinfo`, so `libc` is now a direct dependency
  there. It was already in the lock file.
- OSC 7 was rejected, as it needs setup in the user's shell.
- If the lookup fails, or the directory cannot be entered, as when it has been deleted, the
  pane starts in the server's.

**Deviations from the plan.** None in behaviour. The test of an empty workspace covers
`open` only, as `open-below` does nothing there.

**Consequences.**

- The first pane of an empty workspace has no focused pane, so it starts in the server's
  directory.
- Only the directory is taken over. The environment is still that of the client that
  started the server.
- Paths are physical: a directory entered through a symlink shows its real path.
- The child may be reaped just before the lookup. The result is then the server's
  directory, or in theory that of a process that reused the id. This is accepted.
- The macOS lookup is type-checked but has not run on a Mac.

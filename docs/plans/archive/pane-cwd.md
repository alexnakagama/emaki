Status: done 2026-12-25
# New panes keep the focused pane's directory
**Goal:** A pane opened with `open` or `open-below` starts in the directory of the pane that was focused, not in the server's.
**ADR:** new `0022` (task 5); amends the consequence at `docs/decisions/0011-client-and-socket.md:44`.
## Decisions
- `Effect::Spawn` names the source pane (`from`), not a path. Core stays pure; the runtime looks the directory up when it carries the effect out.
- `PaneInput` keeps the child's pid and gets `cwd()`. It takes no lock, so it is safe on the core thread.
- Use the terminal's foreground process group first, then the pane's own child. This follows nested shells, and still works when the foreground process is unreadable (`sudo`).
- Find the group by pid (`tpgid`), not `tcgetpgrp` on a duplicated master fd: a duplicate would keep the PTY open after its owner drops it.
- Linux reads `/proc`. macOS calls `proc_pidinfo`, so `libc` becomes a direct dependency on macOS only (already in the lock file).
- OSC 7 rejected: it needs shell setup by the user.
- A failed lookup leaves `PaneOptions.cwd` as it was. `alacritty_terminal` already ignores a failed `chdir`, so a deleted directory falls back to the server's.
## Assumptions
- ⚠ The first pane of an empty workspace has no focused pane, so it starts in the server's directory.
- Always on, with no config setting.
- Only the directory is taken over; the environment still comes from the first client.
- Paths are physical: a directory entered through a symlink shows its real path.
## Touches
- `src/term/cwd.rs` (new), `src/term.rs`, `src/term/pane.rs`, `Cargo.toml` (modify)
- `src/server/core.rs`, `src/server/runtime.rs`, `tests/session.rs` (modify)
- `docs/decisions/0022-pane-directory.md` (new), ADR 0011, `docs/architecture.md` (modify)
## Risks
- The macOS branch can only be type-checked on this machine; its behaviour needs a run on a Mac.
- The child may be reaped just before the lookup. The result is then the fallback, or in theory a reused pid's directory; accepted.

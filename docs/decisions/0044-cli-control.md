# 0044: CLI control

Status: accepted (2026-12-26); amends [0009](0009-core-behaviour.md) (failed spawns),
[0010](0010-server-runtime.md) (only render sends) and [0026](0026-named-sessions.md)
(reserved names);
amended by [0046](0046-keep-panes.md) (kept panes)

**Context.** A running session could only be driven from an attached terminal, so a script
could not open a pane or run a program in one.

**Decision.** `emaki run <session> <command> [-- <program> [<arg>...]]` runs a bindable
command, by the name it has in `config.toml`, in a running session.

- `ClientMsg::Run` takes the place of `Hello`, as `Kill` may, and gets one `Ran` reply. No
  client is attached, so the view's size and the active client stay. The socket thread
  sends the reply itself, not render.
- A command acts on the focused pane of the active workspace, as its key does. There are no
  pane ids yet.
- The server parses and checks the name, so the errors are in one place. The client only
  checks the syntax.
- `detach`, `reload`, `help`, `rename-pane`, `rename-workspace` and the `scroll` commands
  are refused: they need someone at the keys, and
  [0043](0043-config-reload.md) ruled out a reload command.
- Only `open`, `open-right` and `open-below` take a program. It starts in the caller's
  directory, while a plain `open` keeps the focused pane's. It is not part of the core's
  events or effects: the runtime hands it to the spawn.
- A spawn now returns why it failed, which `run` reports. The pane is still closed through
  `PaneExited`. An open command whose effects spawn nothing had no room.
- While a paste or mouse report is incomplete the command is refused, to be tried again, as
  moving the focus would split the paste between two panes.
- A command that moves the focus ends scroll mode and a rename, returns the scrolled pane to
  live output and drops a selection drag.
- A command that changes nothing, such as `focus-left` at the edge, succeeds.
- Success prints nothing and exits with 0. A command refused or failed, or no such session,
  exits with 1, and wrong syntax or a bad session name with 2. Closing the last pane
  succeeds: the reply is sent before the session ends.
- The protocol is at version 5, and `run` is a reserved session name.

**Deviations from the plan.** A command that moves the focus also returns the scrolled pane
to live output and drops a selection drag, as a click does; the plan only forgot the keys'
mode. The runtime's check is `Core::command`, as `Core::run` is already the thread's loop.

**Consequences.**

- The pane closes when its program ends, so the output of `-- cargo test` is lost unless the
  program is wrapped in a shell. `--keep` leaves it open
  ([0046](0046-keep-panes.md)).
- From inside a pane, `run` acts on the focused pane, which may not be the caller's.
- The program gets the server's environment and `PATH`, not the caller's
  ([0011](0011-client-and-socket.md)).
- Arguments must be UTF-8; the directory need not be.
- `run` always names its session. Sending text, pane ids and queries are not provided.
- The client waits 5 s for the reply. After that it reports no answer, though the command
  may still be carried out.
- Sessions still running speak version 4, so end them with the old binary before upgrading.
- A session already named `run` can no longer be named on the command line.

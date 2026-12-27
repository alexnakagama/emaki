# 0045: Program keys

Status: accepted (2026-12-27); amends [0009](0009-core-behaviour.md) (failed spawns) and
[0015](0015-configuration.md) (key values); amended by [0046](0046-keep-panes.md) (kept panes)

**Context.** A key could run only a command, so a program used often, such as `lazygit`,
had to be typed into a new pane's shell or started with `emaki run`
([0044](0044-cli-control.md)).

**Decision.** A `[keys]` entry such as `g = { open = ["lazygit"] }` makes a key after the
prefix open a pane running that program.

- The value is a table with one entry: `open`, `open-right` or `open-below`, and a non-empty
  array of the program and its arguments, as `shell` is written. There are no quoting rules.
- A key has a command or a program, not both, and a program replaces the key's default. The
  prefix can have neither.
- `Command` stays `Copy`, so programs are in a second map in `Bindings`. A `Vec` in
  `Command` would touch every use of it.
- `Effect::Spawn` carries the program. Unlike with `emaki run`, the core knows it here, so
  0044's reason to leave it out does not hold.
- The program starts in the focused pane's directory, as with a plain `open`.
- The file is read without looking for the program: a missing `lazygit` must not stop a
  session from starting.
- A pane that a key cannot start is closed as before, and a notice, `could not start ...`,
  says why until the next input. This covers the shell too, which failed silently. A command
  from `emaki run` reports to its caller and shows no notice.
- The help lists each program at the end of "Panes" as its program and arguments, cut to 40
  characters. The key hints do not list them.
- Control characters in arguments are drawn as spaces, in the help and in the notice.
- A program key does not repeat without the prefix, as `open` does not.

**Consequences.**

- The pane closes when its program ends, so `["ls"]` only flashes. `keep = true` leaves
  it open ([0046](0046-keep-panes.md)).
- The program gets the server's environment and `PATH`
  ([0011](0011-client-and-socket.md)), so one on the shell's `PATH` alone is not found.
- With no room for another pane, the key does nothing, as `open` does.
- At 24 rows the help has room for one program. With more, its last lines give way to `…`.
- The protocol does not change.

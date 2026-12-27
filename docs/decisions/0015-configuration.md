# 0015: Configuration

Status: accepted (2026-12-24)

**Context.** The prefix, the keys after it, the history size, the shell and the column
widths were constants. [ADR 0004](0004-prefix-keybindings.md) already promised a
configurable prefix.

**Decision.**

- The file is TOML, read with `toml` and `serde`. Unknown fields are errors.
- It is `$XDG_CONFIG_HOME/emaki/config.toml`, else `$HOME/.config/emaki/config.toml`, on
  macOS too. Only absolute values of the variables count. Without a file, everything is
  the default.
- It is read once per server. The client loads it before starting one, so that an error
  reaches the terminal, and the server loads it again, so that nothing new crosses the
  command line. Attaching to a running session does not read it.
- `[keys]` is merged over the default bindings, and `"none"` unbinds.
- Each key has one spelling, so TOML itself rejects a key bound twice. `alt-` and `esc`
  cannot be bound: both start with the byte that begins every sequence, and reads are not
  timed. `ctrl-i` and `ctrl-m` are written `tab` and `enter`.
- The prefix must be a `ctrl-` key that is not also bound. `Keys` looks for one byte, and
  a printable one could not be typed.
- Whether a key repeats belongs to the command, not to the binding.
- `core` owns `Key`, `Command`, `Bindings` and `Settings` and knows nothing of serde.
  `config` depends on `core`, never the reverse.
- The shell's program is looked for when the file is loaded: a pane whose shell cannot
  start only shows that it has exited.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- Changes to the file take effect with the next server, or with a reload
  ([ADR 0043](0043-config-reload.md)).
- A running session is reached even if the file has since been broken.
- A shell that exists but fails to run, such as a file without the execute bit, still ends
  the pane with no explanation.
- `shell` replaces the default outright, so on macOS it is a login shell only if its
  arguments say so.
- A prefix of `ctrl-u` or `ctrl-d` hides that scroll mode key.
- An error in a value names its line. The two about the prefix (not a `ctrl-` key, or also
  bound) name only the file.
- The keys of scroll mode, the width presets and colours cannot be configured.

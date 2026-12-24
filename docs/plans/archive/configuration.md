Status: done 2026-12-24
# Configuration
**Goal:** Read `config.toml` when a server starts: prefix, prefix-mode bindings, scrollback, shell, default column width and resize step.
**ADR:** builds on [0004](../../decisions/0004-prefix-keybindings.md) and [0009](../../decisions/0009-core-behaviour.md); new 0015 in the last task.
## Decisions
- TOML through `toml` 1 and `serde` 1 (derive), with `deny_unknown_fields` — error positions come for free.
- Path: `$XDG_CONFIG_HOME/emaki/config.toml`, else `$HOME/.config/emaki/config.toml`, on macOS too. Only absolute values count, as in `protocol/dir.rs`. No file means the defaults.
- Read once per server; a running session ignores edits. `start_server` loads it first, so an error reaches the user's terminal before a server exists, and attaching to a running session never reads it. The server then loads it again itself: nothing new crosses the command line.
- Fields: `prefix = "ctrl-b"`, `scrollback = 10000`, `shell = ["fish", "-l"]`, `column-width = "half"` (or `one-third`, `two-thirds`, `full`, or cells), `resize-step = 5`, and `[keys]` with `key = "command"`.
- `[keys]` is merged over the default bindings; `"none"` unbinds.
- Each key has exactly one spelling, so TOML itself rejects a key bound twice: a printable character, `space`, `enter`, `tab`, `up`, `down`, `left`, `right`, `page-up`, `page-down`, `ctrl-a`..`ctrl-z`, `ctrl-space`. `ctrl-i` and `ctrl-m` are refused in favour of `tab` and `enter`.
- `alt-` and `esc` are not bindable — both start with the byte that begins every sequence, and reads are not timed.
- The prefix must be a `ctrl-` key: `Keys` looks for one byte, and a printable one could not be typed.
- `core` owns `Key`, `Command` and `Bindings` and stays free of serde; `config` depends on `core`, never the reverse.
- Whether a command repeats stays a property of the command, not of the binding.
## Assumptions
- Scroll-mode keys, width presets, colours, timeouts and reload are out of scope.
- ⚠ A prefix of `ctrl-u` or `ctrl-d` hides that scroll-mode key. Allowed, and noted in the ADR.
- ⚠ `shell` replaces the default outright, so on macOS it is a login shell only if its arguments say so.
- `scrollback` is capped at 1,000,000 lines; `resize-step` is 1 to 255.
## Touches
- `src/config.rs`, `src/server/core/bindings.rs` (new)
- `src/server/core.rs`, `src/server/core/keys.rs`, `src/server/{runtime,daemon,socket}.rs`, `src/client/connect.rs`, `src/main.rs`, `src/lib.rs`, `Cargo.toml`, `tests/session.rs` (modify)
- `docs/decisions/0015-configuration.md` (new), `docs/architecture.md`, `CLAUDE.md` (modify)
## Risks
- A shell that cannot start is swallowed at `runtime.rs:257`, and the user sees only `[exited]`. So `config` checks that the program exists; one that exists but fails to run still ends that way.
- `tests/session.rs` would pick up the developer's own config through `XDG_CONFIG_HOME`; task 6 clears it.

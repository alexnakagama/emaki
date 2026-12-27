Status: done 2026-12-27
# Program keys
**Goal:** a `[keys]` entry such as `g = { open = ["lazygit"] }` makes a key after the prefix open a pane running that program.
**ADR:** new 0045; amends [0015](../../decisions/0015-configuration.md) (key values) and [0009](../../decisions/0009-core-behaviour.md) (failed spawns); builds on [0044](../../decisions/0044-cli-control.md).
## Decisions
- The value is a table with one entry: `open`, `open-right` or `open-below`, and a non-empty array of the program and its arguments — the same form as `shell`, with no quoting rules.
- `Command` stays `Copy`; programs live in a second map in `Bindings` — a `Vec` in `Command` would touch every use of it.
- A key is in one of the two maps, never both, so the hints and the help of `open` do not list program keys.
- `Effect::Spawn` gains `program` — unlike `emaki run`, the core knows the program here, so 0044's reason to keep it out does not hold.
- The program starts in the focused pane's directory, as a plain `open` does.
- Programs are not looked for when the file is read — a missing `lazygit` must not stop a session from starting, as a missing shell does.
- A spawn that fails from a key shows a notice, `could not start ...`, until the next input; today it is silent. This covers the shell too.
- The help lists program keys at the end of "Panes", one line each, with no heading of their own — it has room for one more line at 24 rows.
- The keys do not repeat without the prefix, as `open` does not.
## Assumptions
- ⚠ The pane closes when its program ends, so `["ls"]` only flashes; a `hold` option is a later feature.
- ⚠ The program gets the server's environment and `PATH` (ADR 0011), so a program only on the shell's `PATH` is not found.
- A key with no room for a pane does nothing, as `open` does today.
- `emaki run` and the protocol do not change, so `VERSION` stays 5.
## Touches
- `src/server/core/bindings.rs`, `src/server/core/keys.rs`, `src/server/core.rs`, `src/server/runtime.rs` (modify)
- `src/server/render/help.rs`, `src/server/render/compose.rs`, `src/config.rs`, `tests/session.rs` (modify)
## Risks
- With two or more program keys the help is taller than 24 rows, and its last lines give way to `…`.
- Arguments can hold control characters, which the help and the notice would draw as they are; both must replace them.

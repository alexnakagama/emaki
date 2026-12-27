Status: done 2026-12-26
# CLI control
**Goal:** `emaki run <session> <command> [-- <program> [args…]]` acts on a running session from the shell: it runs a bindable command, or opens a pane running a program.
**ADR:** new 0044; amends [0009](../../decisions/0009-core-behaviour.md) (failed spawns), [0010](../../decisions/0010-server-runtime.md) (render alone sends), [0026](../../decisions/0026-named-sessions.md) (reserved names).
## Decisions
- `Run` takes the place of `Hello`, like `Kill`, and gets one `Ran` reply — no client is attached, so the view's size and active client stay.
- Commands act on the focused pane of the active workspace, as their keys do — no pane ids yet.
- The server parses and checks the command name — one place for the errors; the client only checks the syntax.
- Refused: `detach`, `reload`, `help`, `rename-*`, `scroll*` — they need a typist or a key mode; ADR 0043 rules out a reload command.
- Only `open`, `open-right` and `open-below` take a program.
- A program starts in the caller's directory; a plain `open` keeps the focused pane's.
- "No room" is an open command whose effects have no `Spawn`; the runtime sees that, so `Effect` does not change.
- The program stays out of the core: `Core::run` hands it to `spawn` — avoids a field on `Effect::Spawn` and its eight tests.
- While a paste or mouse report is incomplete the command is refused with "try again" — moving the focus would split the paste between panes.
- Exit codes: 0 done, 1 refused or failed, 2 wrong syntax or session name. Success prints nothing.
- A command that changes nothing (`focus-left` at the edge) succeeds, as its key does silently.
- `VERSION` goes to 5; `run` becomes a reserved session name.
## Assumptions
- ⚠ The pane closes when its program ends, so the output of `-- cargo test` is lost unless the caller wraps it in a shell. Keeping it open is a later feature.
- ⚠ From inside a pane, `run` acts on the focused pane, which may not be the caller's.
- The program gets the server's environment and `PATH`, not the caller's (ADR 0011).
- Arguments must be UTF-8, as `PaneOptions::command` holds `String`s; the directory need not be.
- `run` always names its session; there is no default to `main` or to `EMAKI`.
- Sending text, pane ids and queries are out of scope.
## Touches
- `src/protocol.rs`, `src/protocol/name.rs`, `src/server/core.rs`, `src/server/core/bindings.rs` (modify)
- `src/server/runtime.rs`, `src/server/socket.rs`, `src/client/control.rs`, `src/main.rs`, `tests/session.rs` (modify)
## Risks
- `close` on the last pane makes `carry_out` return `Err(Stop)`: the reply must be sent before that is passed on, or the client reports a failure.
- After the upgrade, sessions still running speak version 4 and must be ended with the old binary.

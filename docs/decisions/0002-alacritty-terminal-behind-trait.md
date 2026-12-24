# 0002: alacritty_terminal behind a trait

Status: accepted (2026-12-24)

**Context.** Every pane needs a full terminal emulator, and writing one would consume
the project. `alacritty_terminal` is mature and provides scrollback and reflow.
`libghostty-vt` is a possible alternative.

**Decision.** Use `alacritty_terminal`, imported only by `term` and exposed to the
rest of emaki through a small trait.

**Consequences.** The backend can be replaced without touching other modules, but
`term` must translate cells and events into emaki's own types.

Status: done 2026-12-27
# Keep finished panes
**Goal:** a pane opened with `keep` stays after its program ends, showing its last output and exit status, until it is closed.
**ADR:** new 0046; amends [0044](../../decisions/0044-cli-control.md) and [0045](../../decisions/0045-program-keys.md) (a pane closes when its program ends).
## Decisions
- Opt in per program: `{ open = ["cargo", "test"], keep = true }`, and `emaki run --keep <session> <command> -- <program>...`. Existing keys and scripts are unchanged.
- The runtime decides: it reports a kept pane's end as `PaneEnded`, any other as `PaneExited`. `PaneExited` still means "close it", so failed spawns and existing tests keep their path.
- On `PaneEnded` the runtime drops `PaneInput` but not the screen — writes, pastes and focus then do nothing, a reused pid is never asked for its directory, and scroll, search, copy and resize still work.
- The start directory of a kept pane is remembered, so a pane opened from a finished one starts there and not in the server's.
- Enter alone (`b"\r"`) closes a finished pane, as `x` does; other typing and pastes are dropped. Prefix keys and scroll mode are unaffected.
- A finished focused pane asks for legacy keys, or Enter arrives encoded if its program left kitty mode on.
- The status goes first in the bar (`exited 1: name`), so cutting a long name keeps it. A focused pane also gets a notice naming Enter, which is seen without a bar.
- No re-run; a later feature.
## Assumptions
- ⚠ Status 0 is shown too (`exited 0`); a signal is `killed by signal 9`; an unknown status is `ended`.
- With no name or title the bar shows only the status, not `shell`.
- A pane that ends out of sight gets the activity mark, if `activity` is on.
- `--keep` without a program is a usage error. `keep = false` is accepted and is the default.
- A kept last pane keeps the session alive. The help does not say which keys keep.
## Touches
- `src/config.rs`, `src/protocol.rs`, `src/main.rs` (modify)
- `src/server/core.rs`, `src/server/core/bindings.rs`, `src/server/core/keys.rs` (test only), `src/server/runtime.rs` (modify)
- `tests/session.rs`, `docs/architecture.md` (modify), `docs/decisions/0046-keep-panes.md` (new)
## Risks
- Protocol goes to 6: a running server must be ended before upgrading, as with earlier bumps.
- A program that dies on the alternate screen leaves that screen, which has no history to scroll.
- Enter typed just as the program ends closes the pane and loses its output.

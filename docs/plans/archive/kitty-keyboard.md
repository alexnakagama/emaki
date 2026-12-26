Status: done 2026-12-26
# Kitty keyboard protocol
**Goal:** A program in a pane can ask for kitty key reporting and get it from every client's terminal that supports it, while the prefix, bindings, scroll mode and search keep working.
**ADR:** [0035](../../decisions/0035-kitty-keyboard.md). Extends [ADR 0018](../../decisions/0018-host-modes.md).
## Decisions
- The focused pane's flags are mirrored to the host, like the cursor keys, and its keys pass through unchanged. Rejected: always asking the host for all flags and re-encoding per pane, which needs a full key encoder.
- All five flags are mirrored, as the backend tracks and reports them all.
- Written as `CSI = flags ; 1 u` (set), never push and pop: frames are diffs, and a set cannot get out of step. Leaving sets 0 before leaving the alternate screen.
- While emaki reads the keys itself (prefix, scroll, search, help) the host is set to 0, so shifted keys such as `%` arrive as text in any layout. Repeat and browse keep the flags, as their next key may be the pane's.
- Keys emaki reads are first turned into legacy bytes; the bindings and mode tables stay as they are. This also covers keys typed before the host has switched.
- Releases and lone modifier keys are silent in emaki's modes: letting go of `Ctrl-b` must not end the prefix.
- Sent unconditionally, as `4:3` is; no detection and no protocol change.
## Assumptions
- ⚠ A pane is told the protocol is on even if a client's terminal lacks it; programs then get legacy keys, which they still read.
- ⚠ Hosts without the protocol ignore `CSI = 0 u`; to check by hand, Terminal.app above all.
- Flags are as old as the last frame, as in ADR 0018: a key typed during a focus change may arrive in the old form.
- A key split across reads is still not reassembled.
## Touches
- `src/server/core/kitty.rs` (new)
- `src/term.rs`, `src/term/screen.rs`, `src/server/render.rs`, `src/server/render/{diff,viewer,painter}.rs`, `src/client/terminal.rs`, `src/server/core.rs`, `src/server/core/keys.rs`, `tests/session.rs` (modify)
- `docs/architecture.md` (modify), `docs/decisions/0035-kitty-keyboard.md` (new)
## Risks
- ⚠ Backend bug, reachable once this is on: at 4096 unpopped pushes, `push_keyboard_mode` removes from the empty `title_stack` and panics (`alacritty_terminal` 0.26.0, `term/mod.rs:1295-1296`). About 20 KB of hostile output would kill that pane's thread. Accepted here; report upstream and record it in the ADR.
- `CSI ? u` answers from the backend's stack, so flags given with `CSI = u` work but are not reported.

Status: done 2026-12-25

# Host modes: bracketed paste and application keys
**Goal:** Pasted text reaches the focused pane as text, never as key bindings, and the host terminal encodes arrows and keypad keys the way the focused program asked for.
**ADR:** closes what [0009](../../decisions/0009-core-behaviour.md) and [0014](../../decisions/0014-scrollback.md) defer; new 0018 in the last task.
## Decisions
- Host bracketed paste is always on, not mirrored — otherwise a pasted `Ctrl-b` is still the prefix over any program that has not asked for brackets. The markers are removed again for those programs.
- `PaneInput` decides about the markers, from an `AtomicBool` that `PaneScreen::snapshot` refreshes — core never sees modes and never locks a terminal. The choice is made at the start of a paste and kept until its end.
- For a program without brackets, `\r\n` and `\n` become `\r` — hosts do this themselves only when bracketed paste is off.
- Pastes are streamed, not buffered; only a partial end marker is held back between reads, which needs no timer because the end always follows.
- `?1` (cursor keys) and the keypad mode are mirrored by render as `Frame` fields, so `diff` and `forget_frame` cover changes, focus moves and new clients.
- Render, not the client's `ENTER`, turns `?2004` on, with each full frame — an older running server never gets markers it cannot parse, so `VERSION` stays 1.
## Assumptions
- ⚠ A paste in scroll mode is swallowed whole and the mode stays, as for unbound keys. The alternative is to leave the mode and paste.
- A paste after the prefix cancels the prefix and is sent; one in repeat mode ends the repeat.
- If the focus changes mid-paste because the pane ended, the rest is dropped, not sent to the next pane.
- Out of scope: focus events (`?1004`), mouse modes, cursor shape.
## Touches
- `src/term.rs`, `src/term/{listener,screen,pane}.rs`, `src/server/{core,runtime}.rs`, `src/server/core/keys.rs` (modify)
- `src/server/render.rs`, `src/server/render/{diff,painter}.rs`, `src/client/terminal.rs`, `tests/session.rs` (modify)
- `docs/decisions/0018-host-modes.md` (new), ADRs 0009, 0010 and 0014, `docs/architecture.md` (modify)
## Risks
- A start marker split across two reads is not recognised, the same limit as split keys; its paste is read as keys.
- Modes are as old as the last frame: a key or paste sent right after a program changes them may use the old ones.
- A client lost mid-paste leaves the program inside a paste until the next attach ends it (task 3).

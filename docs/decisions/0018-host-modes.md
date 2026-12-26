# 0018: Host modes: bracketed paste and application keys

Status: accepted (2026-12-25)

**Context.** Input bytes reach panes unchanged, and [the core](0009-core-behaviour.md) cannot
see terminal modes. So pasted text was parsed as keys, where a `Ctrl-b` in it was the prefix
and a `q` [left scroll mode](0014-scrollback.md), and the host terminal encoded arrows and
keypad keys without regard to what the focused program had asked for.

**Decision.**

- Bracketed paste is always on in the host, not mirrored from the pane. Otherwise a pasted
  `Ctrl-b` would still be the prefix over any program that had not asked for brackets.
- `Keys` looks for the start marker before the prefix and every mode, anywhere in a read.
  Up to the end marker nothing is a key. A paste cancels the prefix and ends a repeat.
- A paste in scroll mode is swallowed whole and the mode stays, as for unbound keys.
- Pastes are streamed as `Paste::Start`, `Text` and `End`, not buffered. Only a partial end
  marker is held for the next read, which needs no timer because the end always follows.
- `PaneInput` decides whether the program gets the markers, from an `AtomicBool` that
  `PaneScreen::snapshot` refreshes, so the core never locks a terminal. It chooses at the
  start of a paste and keeps the choice to its end.
- For a program without brackets `\r\n` and `\n` become `\r`, which hosts do themselves only
  when bracketed paste is off.
- If the focused pane ends mid-paste, the rest is dropped, not sent to the next one. A client
  that attaches ends a paste the last one left open: `Event::Attach` replaces the `Resize`
  sent on attach.
- Cursor keys (`?1`) and the keypad mode are mirrored by render as fields of `Frame`, so
  `diff` and `forget_frame` cover changes, focus moves and new clients.
- Render, not the client, turns `?2004` on, with each full frame. An older running server
  never gets markers it cannot parse, so the protocol and its version do not change.
- On leaving, the client turns all three modes off.

**Deviations from the plan.** None in behaviour. `Paste` holds a `Vec`, so unlike `Scroll`
it is not `Copy`.

**Consequences.**

- A start marker split across two reads is not recognised, and that paste is read as keys.
  The same limit as for split keys in [ADR 0009](0009-core-behaviour.md).
- An end marker inside the pasted text ends the paste there, unless the host strips it.
- Modes are as old as the last frame: a key or paste sent right after a program changes them
  may use the old ones.
- A client lost mid-paste leaves the program inside a paste until the next attach.
- Leaving resets the modes to off, not to what the host had before.
- Focus events (`?1004`), mouse modes and the cursor's shape are not covered here. Mouse
  modes are in [0019](0019-mouse.md), and the cursor's shape in [0031](0031-cursor-shape.md).

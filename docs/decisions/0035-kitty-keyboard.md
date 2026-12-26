# 0035: Kitty keyboard protocol

Status: accepted (2026-12-26)

**Context.** Legacy key bytes cannot tell `Shift+Enter` from Enter, or `Ctrl-i` from Tab.
Programs ask for [kitty's protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/) to get
them apart, but the backend left it off, and a host that reports keys that way sends a prefix
emaki did not recognise.

**Decision.** Extends [ADR 0018](0018-host-modes.md).

- The backend tracks the protocol, and `Modes` carries all five of its flags.
- The focused pane's flags are mirrored to the host, like the cursor keys, and its keys pass
  through unchanged. Rejected: asking the host for every flag and encoding again for each
  pane, which needs a full key encoder.
- Render writes `CSI = flags ; 1 u`, which sets them, never push or pop: frames are diffs,
  and a set cannot get out of step. On leaving, the client sets 0 before it leaves the
  alternate screen, as the host keeps the flags per screen.
- While emaki reads the keys itself (prefix, scroll, search and help) the host is set to 0,
  so that shifted keys such as `%` arrive as text in any layout. After a repeat or the mouse
  the flags stay, as the next key may be the pane's.
- `server::core::kitty` turns a kitty key into its legacy bytes, so the bindings and the mode
  tables stay as they are. It covers the prefix in normal mode, and keys typed before the
  host has switched.
- A release, or a lock or modifier key on its own, does nothing in emaki's modes: letting go
  of `Ctrl-b` must not end the prefix. In normal mode all but the prefix reaches the pane.
- A key with no legacy form, such as one with Alt, is read whole and treated as unbound.
- The sequence is sent to every host, with no detection and no change to the protocol between
  client and server.

**Deviations from the plan.** None in behaviour. The workspace slide's `blend` copies a
frame's modes too, so it also carries the flags.

**Consequences.**

- A pane is told the protocol is on even if a client's terminal lacks it. Its program then
  gets legacy keys, which it still reads.
- A host without the protocol should ignore `CSI = 0 u`. This has not been checked by hand,
  on Terminal.app above all.
- Flags are as old as the last frame, as in ADR 0018: a key typed during a focus change may
  arrive in the old form. A key split across reads is still not reassembled.
- The prefix typed twice sends the program the prefix's legacy byte.
- The backend answers `CSI ? u` from its stack, so flags given with `CSI = u` work but are
  not reported. It also drops them when the screen is swapped, restoring the pushed value.
- A bug in the backend can now be reached: at 4096 pushes without a pop,
  `push_keyboard_mode` removes from the empty title stack and panics
  (`alacritty_terminal` 0.26.0, `term/mod.rs`). About 20 KB of hostile output would end that
  pane's thread. Accepted for now; it is to be reported upstream.

# 0034: Underline colour

Status: accepted (2026-12-26); extends [0008](0008-render-frames.md)

**Context.** The underline colour that a program set with SGR 58 stopped at the pane, so an
editor's coloured diagnostic underlines reached the host terminal in the text's colour.

**Decision.** The underline colour is part of a cell's style, and the host terminal gets it
with the underline.

- It is a field of `Attrs`, not of `Cell`, so the diff's style cache, compose and slides carry
  it with no code of their own.
- `Color::Default` means unset, and the underline takes the text's colour. Every style starts
  from SGR 0, so SGR 59 is never sent.
- A cell without an underline has no underline colour. It would be invisible, and would only
  cause redraws and style changes.
- It is sent with colons, as `58:5:n` or `58:2::r:g:b`. A host that does not know 58 skips the
  whole parameter, where it could read `58;5;1` as blink and bold.
- Colours 0 to 15 are sent as `58:5:n` too, as underlines have no short codes.
- It is sent unconditionally, as the underline styles are. There is no client capability
  detection, config option or protocol change.

**Deviations from the plan.** None.

**Consequences.**

- Panes run with `TERM=xterm-256color`, whose terminfo does not announce underline colour, so
  some programs do not send it unless configured to.
- Search highlights and the selection leave the underline's colour alone, as they do its
  style.
- It assumes that hosts which read `4:3` also read or skip the colon form of 58. This has not
  been checked by hand in real terminals.

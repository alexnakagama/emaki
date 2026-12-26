Status: done 2026-12-26
# Underline colour (SGR 58/59)
**Goal:** The underline colour a program in a pane sets reaches every client's terminal, so an editor's diagnostics keep their coloured underlines.
**ADR:** to write, `docs/decisions/0034-underline-colour.md`. Extends [ADR 0008](../../decisions/0008-render-frames.md).
## Decisions
- The colour is a field of `Attrs`, not of `Cell`: `write_style` keeps its signature, and the style cache in `draw_changes`, compose and slides carry it with no code of their own.
- `Color::Default` means unset, the underline then taking the text's colour. `write_style` starts from SGR 0, so 59 is never sent.
- A colour on a cell without an underline is dropped in conversion: it is invisible, and would only cause redraws and style changes.
- Sent with colons, `58:5:n` and `58:2::r:g:b`: a host that does not know 58 skips the whole parameter, where `58;5;1` could be read as blink and bold.
- Colours 0 to 15 are sent as `58:5:n` too, as underlines have no short codes like 30 to 37.
- Sent unconditionally, as `4:3` is; there is no client capability detection.
## Assumptions
- Search highlights and the selection leave the underline's colour alone, as they do its style.
- ⚠ Hosts that read `4:3` also read or skip colon-form 58; to check by hand in the terminals in use.
## Touches
- `src/term.rs`, `src/term/cell.rs`, `src/term/screen.rs` (test), `src/server/render/style.rs`, `tests/session.rs` (modify)
- `docs/architecture.md` (modify), `docs/decisions/0034-underline-colour.md` (new)
## Risks
- Panes run with `TERM=xterm-256color`, whose terminfo does not announce underline colour, so some programs will not send it unless configured to.

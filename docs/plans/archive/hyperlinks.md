Status: done 2026-12-26

# Hyperlinks (OSC 8)
**Goal:** Links that programs in panes set with OSC 8 reach every client's terminal, which underlines and opens them as it does its own.
**ADR:** to write, `docs/decisions/0033-hyperlinks.md`. Extends [ADR 0008](../../decisions/0008-render-frames.md).
## Decisions
- `Link` is a newtype in `term` over alacritty's `Hyperlink`: that is an `Arc`, so a cell copies it without allocating, and the backend stays behind `term`.
- `Cell` gets `link: Option<Link>`: snapshots, compose, slides and the diff's comparison then carry links with no code of their own.
- The id is always sent, also the one alacritty makes up: the diff draws a link in pieces, and the id is what tells the host they are one.
- A link is tracked apart from the style in `draw_changes`, and closed before the update ends. SGR 0 does not close it.
- Links are checked when written, once per run of cells, not in `convert`, which holds the terminal's lock.
- Not sent, the text drawn plain: a URI empty or over 2083 bytes, an id over 250 bytes, or control characters in either (C1 too, as U+009C could end the sequence early).
- At most 4 MiB of link sequences per update, the rest drawn plain: past the protocol's 16 MiB a frame ends the client (ADR 0017).
- emaki does not open links or filter schemes; that is the host's policy.
## Assumptions
- ⚠ With `mouse = true`, the default, the host sees a click only with its bypass modifier, usually Shift. No new binding; documented instead.
- Equal ids with equal URIs in two panes may be highlighted together by the host. Harmless, so ids are not made unique per pane.
- No config key. Hosts without OSC 8 ignore it.
## Touches
- `src/term.rs`, `src/term/cell.rs`, `src/server/render.rs`, `src/server/render/compose.rs`, `src/server/render/diff.rs`, `src/client/terminal.rs`, `tests/session.rs` (modify)
- `src/term/link.rs`, `src/server/render/link.rs` (new)
## Risks
- Cells drawn plain by the 4 MiB limit count as shown, so they stay plain until they change. Only hostile output gets there.
- Programs that decide by `TERM_PROGRAM` or `VTE_VERSION` whether to print links may not do so in a pane; not addressed here.

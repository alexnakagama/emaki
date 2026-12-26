# 0033: Hyperlinks

Status: accepted (2026-12-26); extends [0008](0008-render-frames.md)

**Context.** Links that a program set with OSC 8 stopped at the pane: their text was drawn, but
the host terminal had nothing to underline or open.

**Decision.** A link is part of its cell, and the host terminal gets it with the text. emaki
does not open links or filter schemes; that is the host's policy.

- `term::Link` wraps alacritty's `Hyperlink`, so the backend stays behind `term`. It is an
  `Arc`, so copying a cell allocates nothing.
- It is a field of `Cell`, so snapshots, compose, slides and the diff's comparison carry it,
  and a change of link alone redraws the cell. What emaki draws itself has none.
- The id is always sent, also one alacritty made up. The diff draws a link in pieces, and the
  id tells the host they are one.
- The diff tracks the link apart from the style, since SGR 0 does not close it, and closes it
  before an update ends. Leaving the host terminal closes one too, for an update cut short.
- A link is checked when it is written, once per run of cells, not while the pane's terminal
  is locked. One with an empty URI or one over 2083 bytes, an id over 250 bytes, or a control
  character in either is not sent, and its text is drawn plain. C1 controls count, as U+009C
  could end the sequence early.
- One update opens links with at most 4 MiB of sequences, and draws the rest plain. A frame
  past the protocol's 16 MiB would end the client
  ([0017](0017-select-and-copy.md)).
- There is no config option and no protocol change. A host without OSC 8 ignores the sequences.

**Deviations from the plan.** None.

**Consequences.**

- With `mouse = true`, the default, a click reaches the host's link handling only with its
  bypass modifier, usually Shift ([0019](0019-mouse.md)).
- Links of two panes with the same id and URI may be highlighted together.
- Cells drawn plain by the 4 MiB limit count as shown, so they stay plain until they change.
- Programs that decide by `TERM_PROGRAM` or `VTE_VERSION` whether to print links may not do so
  in a pane.

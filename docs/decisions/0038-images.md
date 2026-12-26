# 0038: Images

Status: proposed (2026-12-26); would extend [0008](0008-render-frames.md) and
[0037](0037-pixel-size.md)

**Context.** Programs in a pane cannot show images: vte 0.15 discards every APC string, which
is what the kitty graphics protocol is made of, and a frame holds only cells. This settles how
an image gets from a program to the clients' terminals. The constraints:

- Only `term` knows the backend, core never locks a terminal, and the server owns all state.
- A client may attach late, be slow, or be one of several, and each host terminal has its own
  image store.
- Panes scroll, reflow, are clipped, dimmed, zoomed and slid. An image has to follow.
- One message holds at most 16 MiB, and a client gets one frame per ack.

The protocol has two ways to show an image. A *classic* placement is pinned at the cursor. A
*Unicode placeholder* (kitty 0.28) is text: `U+10EEEE`, with the image's id as its foreground
colour and its row and column in the image as combining characters.

**Options.**

| | A. Placeholder cells | B. Placement list beside the grid | C. Pass through to the host |
|---|---|---|---|
| How | Images are cells; data is kept beside the grid | Rectangles anchored to lines, drawn as classic placements | Forward the sequences, rewriting positions |
| Scroll, reflow, history | The backend does it | Ours to track; the backend does not report lines moving | Wrong after the first scroll |
| Clip, zoom, slide | Per cell, as text | Source rectangles recomputed for each frame | Not possible |
| Late or several clients | Data is sent again | Data is sent again | Lost |
| Host terminals | Those with placeholders | All with the protocol | All with the protocol |
| Classic programs | Need translation, later | Direct | Direct |

Replacing the backend was not considered: it reopens [0002](0002-alacritty-terminal-behind-trait.md).
A dominates on following the pane, which is where B's cost and bugs would be. Its price is
fewer host terminals.

**Decision.** A.

```
PTY -> filter (term) -> backend grid: placeholder cells ---> snapshot -> compose -> diff -> client
            \--------> image store: data, sizes ------------/      viewer: uploads --/
```

- **Interception.** `PanePty`'s reader becomes a filter that takes `ESC _ G … ST` out of the
  bytes before the backend parses them. It sees them in order, so its replies precede that to a
  following `CSI c`, which programs rely on to detect support. It needs no terminal lock. After
  a command it wakes render itself, as the backend may have parsed nothing.
- **Store.** Each pane has one, behind its own mutex, shared by the pane's thread and its
  `PaneScreen`. The lock is held briefly and never while taking the terminal's. The data stays
  as the program sent it, in base64; emaki decodes no images. A pane keeps at most 64 MiB and
  drops its oldest images first.
- **Ids.** Programs in different panes pick the same ids, so each transmission gets a 24-bit id
  unique in the server. Sending an id again makes a new one, so its cells count as changed.
- **Cells.** `Cell` gains the image, placement, row and column, resolved in `snapshot`. They are
  explicit because the protocol's inheritance from the left breaks when a pane is cut, and
  apart from `fg` because search and selection recolour it.
- **Clients.** `Viewer` tracks which images its terminal has. It uploads missing ones ahead of
  use, at most 1 MiB per frame so that typing is not held up, and draws their cells blank until
  then. It deletes images that are gone, and all of its own before `Detached`. Uploads ask for
  no replies (`q=2`). They travel in `Frame`, so the protocol version stays 4.
- **Host support.** The server asks each client's terminal with the feature query
  (`a=q,e=T,U=1`) and for its name (`CSI > q`), since older terminals with placeholders do not
  know that query. A terminal counts if it confirms `U=1` or is a known one. Others get blanks.
  Programs are told that images work only if the active client's terminal can show them.

**First slice.** Direct transmission (`t=d`) in chunks, of `f=24`, `f=32` and `f=100`, with or
without `o=z`; virtual placements (`U=1`); delete by id; support queries; upload to clients.
Everything else is answered with an error, if the program gave an id and did not silence it.

**Follow-ups**, each its own plan, in this order:

1. Classic placements. The filter would replace one with the placeholder text for it, using the
   cell size of 0037. Overlaps, z-index and text drawn over an image will differ from kitty.
2. Files and shared memory (`t=f`, `t`, `s`). The server would read paths that a program names,
   possibly one on the far side of ssh, so this needs its own rules.
3. Host terminals without placeholders, by turning runs of image cells into classic placements.
4. Animation, and sixel if there is demand.

**Consequences.**

- Programs that only use classic placements show nothing until follow-up 1.
- An image loses its cells when text overwrites them, as the protocol intends.
- A client that is killed leaves its images in the host until the host's quota evicts them.
- A session with many image panes can hold 64 MiB for each.

**Checked.** alacritty_terminal 0.26 drops the APC and keeps placeholder cells, their combining
characters and colour, through narrowing, widening and scrolling into history. The placeholder
rules and the feature query are from kitty's `graphics-protocol.rst`.

**Not checked.**

- Which programs use placeholders inside emaki, where `TERM` is `xterm-256color`.
- Which host terminals beside kitty draw them. Yazi's documentation lists Ghostty, Rio and Rex.

**Revisit if** the programs people use turn out to need exact classic behaviour, or the backend
gains graphics support.

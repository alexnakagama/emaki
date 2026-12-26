Status: done 2026-12-26

# Images, first slice
**Goal:** A program that shows images with kitty's Unicode placeholders works in a pane, on kitty
and Ghostty hosts.   **ADR:** [0038](../../decisions/0038-images.md) (accepted)
## Decisions
- `Cell` carries an `Arc` to its image, as it does its `Link`, so compose, slides and `fit` need
  no change and a viewer finds the images to upload by scanning its frame.
- A viewer keeps a `Weak` for each image it uploaded and deletes those that no longer upgrade.
  Leaving a workspace therefore does not upload again.
- Row and column are resolved in `snapshot`, left to right within a row. A placeholder whose image
  is unknown is drawn blank.
- An image cell's style is its image id as `38;2`, its placement id as `58:2` and its background;
  dim, inverse and highlights are left out.
- The filter returns `Interrupted`, not `Ok(0)`, when a read held only graphics. It keeps an
  unfinished `ESC _ G` across reads and passes every other byte unchanged.
- Host support is a second reply reader beside `Replies`, which stops looking once all colours
  are in.
- Images are stored whether or not the host can show them; only replies depend on it.
## Assumptions
- ⚠ Known by name (`CSI > q`): `kitty` and `ghostty`. Check Ghostty's real reply in task 10.
- ⚠ Inheritance does not cross a line wrapped by a resize; such cells are blank.
- `d=n/N/r/R`, image numbers (`I`), animation and classic placements are answered with an error.
- No config option and no protocol change.
## Touches
- `src/term/{image,graphics}.rs` (new), `src/server/render/upload.rs` (new)
- `src/term.rs`, `src/term/{cell,screen,pane,pty,listener,testing}.rs`, `src/server/{host,runtime}.rs`,
  `src/server/render.rs`, `src/server/render/{diff,style,viewer,worker}.rs` (modify)
## Risks
- The first shell can ask before the host has replied, and is then told nothing, so it takes
  images as unsupported. Programs started later are fine.
- `diff` clears with `CSI 2 J` on a resize. If a host also drops uploaded images then, the viewer
  must forget what it sent. Task 10 checks this on both hosts.
- The store's lock is taken by the pane's thread and by `snapshot`: copy what is needed out of it
  before `term.lock()`, never inside.

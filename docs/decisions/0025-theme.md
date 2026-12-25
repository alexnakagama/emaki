# 0025: Theme, filled bar items and joined separators

Status: accepted (2026-12-25)

**Context.** Only the accent could be chosen, the status bar marked its active items with
brackets and colour alone, and the lines between panes crossed without joining
([0024](0024-split-tree.md)).

**Decision.**

A `[theme]` table in `config.toml` sets the colours. Every key is optional and takes one of
the 16 colour names, `default` (the terminal's own) or `#rrggbb`.

| Key                | Default                  | Colours                                                         |
|--------------------|--------------------------|-----------------------------------------------------------------|
| `accent`           | `green`                  | what marks the focus: lines, filled items, hint keys, help      |
| `on-accent`        | `black`                  | text of a filled item                                           |
| `separator`        | `bright-black`           | other lines, and the bar's `│`                                  |
| `muted`            | `bright-black`           | inactive workspaces and panes in the bar                        |
| `bar-text`         | `default`                | bar text without a colour of its own                            |
| `bar-background`   | `default`                | bar cells that are not filled                                   |
| `match-text`       | `black`                  | text of a search match                                          |
| `match-background` | `yellow`                 | behind a search match                                           |
| `selection`        | unset: inverse video     | behind the selection                                            |

- The defaults use the terminal's palette and leave the bar unfilled: a fixed bar colour
  can be unreadable on a light scheme.
- The top-level `accent` still works, so that existing files do not break. Setting it and
  `theme.accent` is an error.
- The colours are two structs: `render::Theme` for what is drawn around the panes, and
  `term::Highlight` for matches and the selection, which `term` paints and which must not
  depend on `server`.
- The bar reads `Workspace  1  2 │ 1 sh  2 nvim  3 cargo test`. Each item has a space on
  both sides, and the active workspace and pane are filled. `PREFIX`, `REPEAT` and `SCROLL`
  are filled too. The brackets are gone, and one `│` before the panes replaces the one
  before each.
- Lines join as `├ ┤ ┬ ┴ ┼`. `compose` does it, not `layout`: outer lines come first in
  `Layout::lines`, so a line's ends upgrade the glyphs already drawn, without allocating.
  A junction keeps the colour of the line it sits on.
- There are still no title rows or outer border on panes ([0006](0006-layout-behaviour.md)).
  No pane loses a cell.

This replaces the bar's look in [0021](0021-readable-ui.md), and what
[0024](0024-split-tree.md) says of lines not joining. The rest of both stands.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- Without colour, nothing marks the active workspace or pane.
- Some schemes, such as Solarized Dark, put `bright-black` near the background. `muted` and
  `separator` are the way out.
- The help, the search prompt and the scroll position look as before, in the accent. The
  prompt does not take the bar's colours, so a filled bar loses its fill while a search is
  typed.
- `selection = "default"` draws the selection on the terminal's background and without
  inverse, so it cannot be seen. Leave the key out for inverse video.

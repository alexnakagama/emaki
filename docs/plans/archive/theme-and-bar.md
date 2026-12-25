Status: done 2026-12-25
# Theme, styled bar and joined separators
**Goal:** Make emaki look finished: configurable colours, a status bar with filled active items, and separators that join. No pane loses a cell.
**ADR:** new 0025 (task 9). Keeps [0006](../../decisions/0006-layout-behaviour.md) (no title rows or outer border); replaces the bar look of [0021](../../decisions/0021-readable-ui.md).
## Decisions
- `[theme]` table in `config.toml`; every key optional. Values: the 16 names, `default`, or `#rrggbb`.
- Defaults use the terminal's palette and leave the bar unfilled — a fixed bar colour can be unreadable on light schemes.
- Top-level `accent` keeps working; setting it and `theme.accent` is an error — existing files must not break.
- Two structs: `render::Theme` (chrome) and `term::Highlight` (match, selection) — highlights are painted in `term`, which must not depend on `server`.
- Bar: `Workspace  1  2 │ 1 sh  2 nvim  3 cargo test `. Each item has one space of padding, the active one is filled. Brackets go, and one `│` replaces the one before each pane.
- Joins are made in `compose`, not `layout`: `Layout::lines` lists outer lines first, so a line's ends upgrade glyphs already drawn. No allocation.
- Junction cells keep the colour of the line they sit on; `touches` is unchanged.
## Defaults
| `Theme` field | Default | | `Highlight` field | Default |
|---|---|---|---|---|
| `accent` | `Indexed(2)` | | `text` | `Indexed(0)` |
| `on_accent` | `Indexed(0)` | | `background` | `Indexed(3)` |
| `separator`, `muted` | `Indexed(8)` | | `selection` | `None` (inverse, as now) |
| `bar_text`, `bar_background` | `Default` | | | |
## Assumptions
- ⚠ `Indexed(8)` is readable for inactive names. Some schemes (Solarized Dark) put it near the background; `muted` is the way out.
- Help, search prompt and scroll position keep their look and take `theme.accent`.
## Touches
- `src/server/render/theme.rs` (new), `src/server/render/{bar,compose,help,painter,prompt,worker}.rs`, `src/server/render.rs`
- `src/config.rs`, `src/main.rs`, `src/server/{core,runtime,daemon,socket}.rs`, `src/term.rs`, `src/term/{pane,screen,testing}.rs`
## Risks
- Without colour, nothing marks the active workspace or pane once the brackets are gone.
- Bar text tests assert exact strings and widths (`bar.rs:289-402`); task 6 rewrites them.

# 0020: Status bar, focus and help

Status: accepted (2026-12-25); the bar's content and the help's list are superseded by
[0021](0021-readable-ui.md); amended by [0029](0029-bell-and-activity.md), which forwards and
marks bells; amended by [0039](0039-clickable-bar.md), which makes the bar clickable

**Context.** Only the colour of the lines beside a pane showed the focus, nothing showed
where the view was in the strip or among the workspaces, and the keys could only be learned
from the documentation.

**Decision.**

- A status bar takes the bottom row; `status-bar = false` removes it, and a view of one row
  has none. From the left it lists the workspaces, the columns (brackets around those in
  view, partly counts) and the focused pane's title. At the right is `PREFIX`, `REPEAT` or
  `SCROLL  y copy  q quit`, else the configured keys for help. The empty workspace at the
  bottom is listed only while active.
- The server draws it, as the client holds no state. The core lays the panes out in one row
  less, and `Scene.view` stays the strip's size. `compose` appends the bar below it, so
  mouse and drawing coordinates do not move.
- The bar and the help travel inside `Scene`, so the core's check for a changed scene
  redraws them, on a prefix press too.
- Panes without the focus are dimmed (SGR 2), which keeps their colours. No border is added
  ([0006](0006-layout-behaviour.md)).
- `accent`, one of the terminal's 16 colour names (default `green`), colours what marks the
  focus: the lines beside the focused pane, its scroll position, the bar's active items and
  mode, and the help's border.
- `?` after the prefix (command `help`) shows the bound prefix keys in a box over the strip.
  The next key or mouse press closes it and is swallowed. A paste closes it and still
  reaches the pane.
- Titles come from programs, so the core strips control characters, which would reach the
  host terminal raw, and keeps 256 characters.
- `unicode-width` is now a direct dependency, to measure titles.

This changes three earlier choices: titles are no longer dropped
([0009](0009-core-behaviour.md), [0010](0010-server-runtime.md)), frames now use dim
([0008](0008-render-frames.md)), and one colour can be configured
([0015](0015-configuration.md)).

**Deviations from the plan.** It had any mouse press close the help. The wheel does too;
releases, drags and bare motion are handled as usual and leave it open.

**Consequences.**

- Some terminals draw dim weakly or not at all, above all on the default foreground. It
  cannot be turned off.
- Changing the focus repaints both panes, not just the lines between them.
- Items on the bar cannot be clicked, and bells are still dropped.
- The help does not list the fixed keys of scroll mode, and does not scroll: a view too
  small for it cuts it, ending in `…`.
- A bar too narrow drops the title, then the columns, then the right end.

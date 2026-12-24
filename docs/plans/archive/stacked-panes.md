Status: done 2026-12-24

# Stacked panes

**Goal:** a column holds several panes. `Ctrl-b v` opens one below the focused pane, and `j`/`k` or down/up move focus within the stack.
**Builds on:** ADRs 0006 (layout) and 0009 (core).

## Decisions
- Open below only (no moving panes between columns), always equal heights, `v` as the key.
- Panes are separated by a 1-row divider, and spare rows go to the top panes.
- `v` does nothing if any pane would get less than 1 row.
- If the terminal shrinks below that, panes keep 1 row and the stack shifts to show the focused one. `Placement.y` is therefore signed, like `x`.
- Each column remembers its focused pane, so `h`/`l` return to it. Up/down stop at the ends and repeat without the prefix.
- Closing a focused pane focuses the one above, or else the new first one. The column closes with its last pane.
- Only panes in the same stack are resized; other columns never are.

## Assumptions
- ⚠ Dividers do not join the vertical separators: plain `─` meets plain `│`, without `├` or `┼`.
- ⚠ Green marks only the focused pane's edges, so a vertical separator is green just along that pane's rows.

## Touches
- `src/layout.rs`, `src/server/core.rs`, `src/server/core/keys.rs`, `src/server/render.rs`, `src/server/render/compose.rs`, `src/server/runtime.rs` (tests only)

## Risks
- The exhaustive layout and core tests grow steeply with each new operation. All unit tests take about 3 s now; drop redundant operations if either test passes about 10 s.
- `cargo test <filter>` passes when nothing matches, so check that each run reports tests.

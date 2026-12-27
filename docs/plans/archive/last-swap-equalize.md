Status: done 2026-12-26
# Last pane and workspace, swap, equalize
**Goal:** After the prefix, `;` returns to the last pane, `Tab` to the last workspace, `<` and `>` swap the focused pane with the previous or next one, and `e` gives the workspace's panes even shares.
**ADR:** to write, `docs/decisions/0042-last-swap-equalize.md`. Builds on 0013 (workspaces), 0024 (split tree), 0028 (zoom).

## Decisions
- Commands: `last-pane`, `last-workspace`, `swap-previous`, `swap-next`, `equalize`. All can be rebound. Only the swaps repeat: the others toggle or do nothing the second time.
- Last pane is the second newest of `Workspace::recent`; no new state. After a close it is the next most recent pane.
- Last workspace is one stored workspace id, not an index, since `tidy` renumbers. Pressed twice, it returns. If that workspace is gone, it does nothing.
- Swap exchanges two pane ids in the tree, in `Tree::areas` order. The splits keep their shares, the focus stays with the moved pane, and only those two panes may resize. It stops at the ends, as switching workspaces does.
- Equalize weighs each split by the panes along its axis: `A | (B | C)` gives thirds, `A | (B over C)` gives halves. A split on the other axis counts as its larger side, the recursion `Tree::need` uses.
- Swap and equalize end a zoom if they change something, like a resize (0028).
- The help stays at 20 lines: `open` joins `open right / below`, and the two scroll lines join. `last-pane` and `last-workspace` go on existing lines; swap and equalize get their own.

## Assumptions
- Even means to within a cell or so: the lines and rounding are not spread over the panes.
- ⚠ A move between workspaces (`{`, `}`) also sets the last workspace, if the one left still has panes.
- The bar's key hints stay as they are; they already fill 80 cells (0041).

## Touches
- `src/layout/tree.rs`, `src/layout.rs`, `src/layout/workspaces.rs` (modify)
- `src/server/core.rs`, `src/server/core/bindings.rs`, `tests/session.rs` (modify)
- `docs/architecture.md`, `docs/decisions/0024-split-tree.md` (modify), `docs/decisions/0042-last-swap-equalize.md` (new)

## Risks
- The invariant tests try every sequence of 5 ops. Three more ops in `layout.rs` (20 to 23) double its run; if that is too slow, drop a redundant `Adjust*` op rather than the depth.

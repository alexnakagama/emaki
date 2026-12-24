Status: done 2026-12-24

# Workspaces

**Goal:** a session holds a vertical list of workspaces, each the existing strip of columns. Keys switch between them and carry the focused column along.
**Builds on:** ADRs 0006 (layout), 0009 (core) and 0012 (stacks).

## Decisions
- Dynamic, niri-style: the last workspace is always empty, and any other empty one is removed once you leave it.
- `Ctrl-b J`/`K` go down/up, stop at the ends and repeat without the prefix. `Ctrl-b 1`-`9` jump by position and do not repeat, so digits typed next reach the pane.
- Only whole columns move. The column keeps its width and stack, lands right of the target's focused column, and focus follows it.
- No indicator; panes keep the full height.
- A new pure type `Workspaces` in `layout` owns the list and its invariants. Core calls it instead of handling a `Vec`.
- `Exit` now means no panes in any workspace, not an empty active one.
- Panes in hidden workspaces are resized with the terminal, as off-screen columns already are. Switching and moving resize nothing.

## Assumptions
- ⚠ The move keys are `Ctrl-b }` (down) and `Ctrl-b {` (up), and they repeat. Not explicitly confirmed.
- ⚠ Closing the last pane of a workspace leaves you on a blank screen if other workspaces have panes. `c` opens a pane there, `J`/`K` leave.
- ⚠ A digit past the last workspace does nothing (niri would go to the last one).
- Positions shift when an empty workspace is removed, so digits are not stable names.
- Input typed on an empty workspace is dropped.

## Touches
- `src/layout/workspaces.rs` (new), `src/layout.rs`, `src/server/core.rs`, `src/server/core/keys.rs`
- Tests only: `src/server/render/painter.rs`, `src/server/runtime.rs`
- `docs/decisions/0013-workspaces.md` (new), `docs/architecture.md`, `CLAUDE.md`

## Risks
- Core uses `focused().is_none()` as "session ended" in four places. Missing one ends or freezes the session on an empty workspace.
- Core's exhaustive test grows with every input; it reached 11 s during the stacks work. Swap inputs or add a second, smaller run rather than only adding.

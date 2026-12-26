Status: done 2026-12-26
# Clickable status bar
**Goal:** A left click on a workspace or pane in the status bar goes to it.
**ADR:** builds on [0019](../../decisions/0019-mouse.md), [0020](../../decisions/0020-visible-ui.md), [0025](../../decisions/0025-theme.md); new 0039 at the end
## Decisions
- `render::bar` answers "what is at this column" from the same spans it draws — a second copy of the narrowing rules would drift.
- The core hit-tests `self.scene` (the last scene drawn), not a fresh `scene()` — a report cancels the prefix before the core sees it, and the user clicked what was on screen.
- `BarPane` carries its `PaneId` — an index could name another pane if the same read changed the layout.
- Clicking another pane while zoomed ends the zoom, as moving the focus by key does. `State::focus` must then emit the `Resize`; today it does not, because no click could reach a hidden pane.
- Leaving a pane whose history is being read sends `Scroll::Stop` first, for a workspace click too.
## Assumptions
- Only the left button acts. The wheel, the session's name, `ZOOM`, the mode and the help text do nothing.
- No action on the hints after a prefix (the click only cancels the prefix, as now) or while the search prompt covers the bar.
- Clicking the active workspace or focused pane changes nothing, and keeps a zoom or scroll.
- No new setting: `mouse = false` already turns it off.
- An item's click area includes the space on each side of it.
## Touches
- `src/server/render.rs`, `src/server/render/bar.rs`, `src/server/core.rs` (modify)
- `docs/decisions/0039-clickable-bar.md` (new); `docs/decisions/0020-visible-ui.md`, `docs/architecture.md` (modify)
## Risks
- With clients of different sizes, the bar clicked is the one laid out for the last scene (ADR 0030); not checked by hand.

Status: done 2026-12-25
# Select and copy
**Goal:** Select text in scroll mode with a keyboard cursor and copy it to the host clipboard; forward copies made by programs in panes.
**ADR:** builds on [0014](../../decisions/0014-scrollback.md) (scroll mode) and [0005](../../decisions/0005-runtime-architecture.md) (render thread owns terminals); new 0017 in the last task.
## Decisions
- Scroll mode always has a cursor, starting on the program's; the view scrolls only when the cursor hits an edge (as tmux). This replaces ADR 0014's "`k`/`j` move the view a line".
- New keys: `h`/`l`/left/right, `w`/`b`/`e`, `0`/`^`/`$`; `v` selects characters, `V` lines (again: clears; the other: switches kind); `y` copies and leaves. Not configurable, like the rest of the mode.
- Use `alacritty_terminal`'s vi mode and `Selection` inside `PaneScreen` — they already follow output, resizes and wide characters.
- Selected cells get `attrs.inverse` flipped in `PaneScreen::snapshot` — `Snapshot`, `compose` and `diff` stay unchanged.
- `y` and programs share one path: `Event::ClipboardStore` -> `PaneEvent::Copy` -> `RenderMsg::Copy` -> OSC 52. So `Screen::scroll` keeps its signature and the core never sees the text.
- The worker appends OSC 52 to the next `Frame` — keeps one frame per ack, and needs no protocol change or `VERSION` bump.
- `base64` 0.22 becomes a direct dependency — already in `Cargo.lock` through `alacritty_terminal`.
## Assumptions
- `y` with nothing selected leaves the mode and copies nothing: the key parser cannot know. `Esc` leaves even with a selection.
- Copies from any pane are forwarded, focused or not. Only the `c` clipboard; `p`/`s` (primary) is dropped. Programs still cannot read the clipboard.
- ⚠ Text over 4 MiB is dropped silently: past `MAX_PAYLOAD` (16 MiB) a frame would end the connection.
- With no client attached a copy is dropped; of several before one frame, the last wins.
- Out of scope: mouse, block selection, search, an internal paste buffer, a copy command for hosts without OSC 52.
## Touches
- `src/term.rs`, `src/term/{screen,listener}.rs`, `src/server/runtime.rs`, `src/server/core/keys.rs`, `src/server/render/worker.rs`, `Cargo.toml`, `Cargo.lock` (modify)
- `docs/decisions/0017-select-and-copy.md` (new), `docs/decisions/0014-scrollback.md`, `docs/architecture.md`, `CLAUDE.md` (modify)
## Risks
- The vi cursor is not moved when a program swaps to the alternate screen: a cursor in the history then indexes outside that grid and panics. Clamp with `scroll_display(Delta(0))` before every read or motion.
- A new `Selection` is empty until `include_all()`, and vi motions do not extend an empty one.
- A program that redraws or erases selected lines clears the selection (backend behaviour); at offset 0 live output still moves the text.
- The host may ignore OSC 52 or need it enabled; emaki cannot tell, so `y` gives no error.

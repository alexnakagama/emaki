Status: done 2026-12-25
# Cursor shape passthrough
**Goal:** Every client's terminal shows the cursor shape and blinking that the focused pane's program asked for (DECSCUSR), and its own default when none was asked for.
Settles what [ADR 0008](../../decisions/0008-render-frames.md) deferred and [ADR 0018](../../decisions/0018-host-modes.md) left out.

## Decisions
- Treat it as a host mode, like `app_cursor`: a field of `Snapshot` and `Frame`, diffed per client. On `Cursor` it would be lost while the cursor is hidden and touch some 20 literals.
- `Option<CursorStyle>`, where `None` is the host's default (`CSI 0 q`). An unset pane must not force a block on a user whose terminal defaults to a bar.
- alacritty hides "unset" behind `Config::default_cursor_style`, so set that to `HollowBlock`, which no escape sequence can ask for, and read it back as `None`. Testing for `Block` would lose an explicit `CSI 2 q`.
- Scroll mode, and so the search prompt over it, uses the host's default: `vi_mode_cursor_style` gets the same sentinel. That cursor is emaki's, not the program's.
- No config option and no protocol change; clients only pass bytes on.

## Assumptions
- ⚠ Scroll mode should not keep the program's shape. To keep it, leave `vi_mode_cursor_style` unset.
- `CSI ? 12 h` without a shape stays `None`; its blinking is dropped.
- Leaving needs no work: `LEAVE` in `src/client/terminal.rs:18-19` already sends `CSI 0 q`.

## Touches
- `src/term.rs`, `src/term/screen.rs`, `src/server/render.rs` (modify)
- `src/server/render/{diff,painter,slide,viewer}.rs` (modify)
- `tests/session.rs`, `docs/architecture.md` (modify), `docs/decisions/0031-cursor-shape.md` (new)

## Risks
- Some terminals read `CSI 0 q` as a blinking block, not the user's configured default. There, attaching alone changes the cursor.

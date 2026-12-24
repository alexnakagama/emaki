# Tasks: render
Status: not started

- [ ] 1. Expose the view size and separators from `layout`
  - edit: `src/layout.rs` | read: `src/layout.rs:161-185`, `src/layout.rs:233-281`
  - contract: `Workspace::view(&self) -> (u16, u16)`; `Workspace::separators(&self) -> impl Iterator<Item = u16>` — `x - 1` of every column but the first, if in view
  - done: `cargo test layout::tests::separators`
- [ ] 2. Add the `server::render` types
  - edit: `src/lib.rs`, `src/server.rs` (new), `src/server/render.rs` (new) | read: `src/term.rs:49-140`
  - contract: `Scene { view: Size, panes: Vec<Placement>, separators: Vec<u16> }` with `From<&Workspace>`; `Frame { size: Size, cells: Vec<Cell>, cursor: Option<Cursor> }` with `Frame::blank(Size)`
  - done: `cargo test render::tests::scene`
- [ ] 3. Composite snapshots into a frame (after: 2)
  - edit: `src/server/render/compose.rs` (new), `src/server/render.rs` | read: `src/layout.rs:19-29`
  - contract: `compose<'a>(scene: &Scene, snapshot: impl Fn(PaneId) -> Option<&'a Snapshot>, into: &mut Frame)` — missing snapshot is blank; cursor only from the focused pane, `None` if clipped
  - done: `cargo test render::compose` (negative `x`, both edges, wide characters cut on each side, size mismatch)

--- session cut: compose -> encode ---

- [ ] 4. Encode styles as SGR
  - edit: `src/server/render/style.rs` (new), `src/server/render.rs` | read: `src/term.rs:102-129`
  - contract: `write_style(out: &mut Vec<u8>, fg: Color, bg: Color, attrs: Attrs)` — always starts from reset (`0;…`)
  - done: `cargo test render::style`
- [ ] 5. Diff two frames into bytes (after: 4)
  - edit: `src/server/render/diff.rs` (new), `src/server/render.rs`
  - contract: `diff(prev: Option<&Frame>, next: &Frame, out: &mut Vec<u8>)` — a wide pair redraws together; control characters are written as spaces
  - done: `cargo test render::diff`
- [ ] 6. Round-trip test through a real emulator (after: 3, 5)
  - edit: `src/term/testing.rs` (new, `#[cfg(test)]`), `src/term.rs`, `src/server/render.rs` | read: `src/term/screen.rs:114-129`
  - contract: `pub(crate) struct Host`: `new(Size)`, `feed(&mut self, &[u8])`, `snapshot(&mut self) -> Snapshot` — keeps the `alacritty_terminal` import inside `term`
  - done: `cargo test render::tests::round_trip` (after successive diffs, the host's cells and cursor equal the last frame)

## Fresh session
- [ ] 7. Write `docs/decisions/0008-render-frames.md` and update `docs/architecture.md`
  - done: both match the shipped behaviour, and the full verify command from `CLAUDE.md` passes

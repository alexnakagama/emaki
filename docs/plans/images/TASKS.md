# Tasks: images, first slice
Status: not started

- [ ] 1. Add the image types and the placeholder codec
  - edit: `src/term/image.rs` (new), `src/term.rs` | read: `src/term/link.rs:1-27`, `src/term.rs:226-262`
  - contract: `Image { id: u32, format: u8, width: u32, height: u32, zlib: bool, data: Vec<u8> }` — `id` 24-bit, nonzero, unique in the process; `data` base64
  - contract: `VirtualPlacement { id: u32, cols: u16, rows: u16 }`; `ImageCell { image: Arc<Image>, placement: VirtualPlacement, row: u16, col: u16 }`, equal by image id
  - contract: `diacritic(n: u16) -> Option<char>`, `diacritic_index(ch: char) -> Option<u16>` — the 297 of kitty's `gen/rowcolumn-diacritics.txt`
  - done: `cargo test --lib term::image`
- [ ] 2. Parse graphics commands and keep the store
  - edit: `src/term/graphics.rs` (new), `src/term.rs` | read: `src/term/listener.rs:19-75`
  - contract: `Images::command(&mut self, body: &[u8], supported: bool) -> Option<String>` — `body` is between `ESC _ G` and `ST`; returns the reply, honouring `q`
  - contract: `Images::get(&self, id: u32, placement: u32) -> Option<(Arc<Image>, VirtualPlacement)>` — placement 0 means any
  - contract: handles `a=t/T/p/q/d`, `m` chunks, the `e` query; 64 MiB, oldest out first
  - done: `cargo test --lib term::graphics`
- [ ] 3. Filter graphics out of the PTY's output
  - edit: `src/term/graphics.rs`, `src/term/pty.rs`, `src/term/pane.rs` | read: `src/term/pty.rs:17-78`, `src/term/pane.rs:148-215`
  - contract: `Filter<R: Read>: Read`, now `PanePty::Reader` — a command cut at any byte gives the same result
  - contract: replies go through `Listener`, then it sends itself `Event::Wakeup`
  - done: `cargo test --lib term::`
- [ ] 4. Tell a pane whether images work
  - edit: `src/term/listener.rs`, `src/term/pane.rs` | read: `src/term/listener.rs:114-236`, `src/term/pane.rs:74-90`
  - contract: `PaneInput::set_graphics(&self, supported: bool)` — off at first; off means no replies
  - done: `cargo test --lib term::pane`
- [ ] 5. Resolve placeholders in snapshots (after: 3)
  - edit: `src/term/screen.rs`, `src/term/cell.rs`, `src/term.rs` | read: `src/term/screen.rs:243-318`, `src/term/cell.rs:8-32`
  - contract: `Cell.image: Option<ImageCell>`; its `ch` is `' '` and `zerowidth` is `None` — id from `Rgb`, `Indexed` and the third diacritic
  - done: `cargo test --lib term::screen`

--- session cut: term -> server ---

- [ ] 6. Draw image cells in the diff
  - edit: `src/server/render/diff.rs`, `src/server/render/style.rs` | read: `src/server/render/diff.rs:95-185`, `src/server/render/style.rs:8-60`
  - contract: `write_image_style(out, &ImageCell, bg: Color)`; text is `U+10EEEE` with row and column — a row or column past 296 is a space
  - done: `cargo test --lib render::diff`
- [ ] 7. Upload to and delete from a client's terminal
  - edit: `src/server/render/upload.rs` (new), `src/server/render/viewer.rs`, `src/server/render.rs` | read: `src/server/render/viewer.rs:48-108`, `src/server/render/pacer.rs:1-60`
  - contract: `Uploads::prepare(&mut self, frame: &mut Frame, out: &mut Vec<u8>) -> bool` — blanks cells not yet ready; `true` asks for another frame
  - contract: `Uploads::clear(&mut self, out: &mut Vec<u8>)`; 4096-byte chunks, `q=2`, at most 1 MiB a call, one image finished before any other command
  - done: `cargo test --lib render::upload`
- [ ] 8. Wire it into the render thread (after: 7)
  - edit: `src/server/render/worker.rs`, `src/server/render/viewer.rs` | read: `src/server/render/worker.rs:31-215`
  - contract: `RenderMsg::Graphics(ClientId, bool)`; a viewer without it blanks every image cell — `let_go` sends `clear` in a last `Frame`
  - done: `cargo test --lib render::worker`
- [ ] 9. Detect host support and pass it on (after: 4, 8)
  - edit: `src/server/host.rs`, `src/server/runtime.rs` | read: `src/server/host.rs:59-145`, `src/server/runtime.rs:294-346`, `src/server/runtime.rs:446-460`, `src/server/runtime.rs:522-550`
  - contract: `QUERY` gains the feature query and `CSI > q`; `GraphicsReplies::take(&mut self, input: Vec<u8>) -> (Vec<u8>, Option<bool>)` — replies are never typed, Alt-_ is not held
  - contract: `fit_graphics(&mut self)` beside `fit_cell`; a new pane is told after it is spawned
  - done: `cargo test --lib server::`
- [ ] 10. Check it in kitty and in Ghostty, by hand with the user
  - `kitten icat --unicode-placeholder <png>`, then: scroll, split, zoom, switch workspace, resize the window, detach and attach, attach both hosts at once
  - done: each step shows the image in both, and typing stays responsive during an upload

## Fresh session
- [ ] 11. Update `docs/decisions/0038-images.md` (accepted, deviations) and `docs/architecture.md:165-180,227-285` from `git diff` + `PLAN.md`
  - done: records shipped behaviour, and verify from `CLAUDE.md` passes

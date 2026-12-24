# Tasks: Select and copy
Status: not started

- [ ] 1. Send copied text to the client as OSC 52
  - edit: `Cargo.toml`, `src/server/render/worker.rs` | read: `src/server/render/worker.rs:28-133`, `:185-260`
  - contract: `RenderMsg::Copy(String)`; `Worker.copied: Option<String>`, set only with a client and at most 4 MiB, cleared on `Attach`, requests a draw
  - contract: `draw` appends `\x1b]52;c;<base64>\x07` after the painted bytes and takes `copied`, even if nothing was painted
  - done: `cargo test --lib server::render::worker` (new: sent once, waits for the ack, dropped without a client, too long)
- [ ] 2. Forward copies made by programs
  - edit: `src/term.rs`, `src/term/listener.rs`, `src/server/runtime.rs` | read: `src/term.rs:26-36`, `src/term/listener.rs:44-103`, `src/server/runtime.rs:243-252`
  - contract: `PaneEvent::Copy(String)` from `Event::ClipboardStore(ClipboardType::Clipboard, text)`; `Selection` ignored; runtime sends `RenderMsg::Copy(text)`
  - done: `cargo test --lib term::listener`
- [ ] 3. Give scroll mode a cursor
  - edit: `src/term.rs`, `src/term/screen.rs` | read: `src/term.rs:64-80`, `src/term/screen.rs:69-133`, `:253-349`; backend `term/mod.rs:389-408`, `:814-900`, `vi_mode.rs:74-203`
  - contract: `Scroll::{Left, Right, NextWord, PrevWord, WordEnd, LineStart, FirstChar, LineEnd}` -> `ViMotion::{Left, Right, SemanticRight, SemanticLeft, SemanticRightEnd, First, FirstOccupied, Last}`; `LineUp`/`LineDown` -> `Up`/`Down`
  - contract: any step but `Stop` turns `TermMode::VI` on if off; `Stop` turns it off. Half and full pages move view and cursor (`vi_mode_cursor.scroll`); `Top`/`Bottom` use `vi_goto_point`, column 0
  - contract: `scroll` and `snapshot` clamp the cursor first while scrolling (see Risks); update step tests to the new `LineUp`/`LineDown`
  - done: `cargo test --lib term::screen` (new: view moves only at an edge; alternate screen entered while at `Top` does not panic, then steps work)
- [ ] 4. Select, highlight and copy (after: 2, 3)
  - edit: `src/term.rs`, `src/term/screen.rs` | read: `src/term/screen.rs:69-133`; backend `selection.rs:60-135`, `:252-268`, `term/mod.rs:529-556`
  - contract: `Scroll::{Select, SelectLines}` start `SelectionType::{Simple, Lines}` at the cursor plus `include_all()`; same kind again clears, the other changes `ty`
  - contract: `Scroll::Copy` sends non-empty `selection_to_string()` as `Event::ClipboardStore` through `self.listener` after unlocking, then acts as `Stop`; `Stop` clears the selection
  - contract: `snapshot` flips `attrs.inverse` where `SelectionRange::contains_cell` holds, with `CursorShape::Hidden` so the ends are included
  - done: `cargo test --lib term::screen` (new: one cell, backwards, wide character, lines, across history, copy with none; keep `rx` alive, `filled()` drops it)

--- session cut: term -> server ---

- [ ] 5. Bind the keys (after: 4)
  - edit: `src/server/core/keys.rs` | read: `src/server/core/keys.rs:83-151`, `:363-428`
  - contract: `scroll_binding` maps `h`/`l`, `ESC [`/`ESC O` + `D`/`C`, `w` `b` `e` `0` `^` `$` `v` `V` `y`; `run` sends `Scroll::Copy` to `Mode::Normal` like `Stop`
  - done: `cargo test --lib server::core::keys` (new: `y` leaves and the next key reaches the pane)
- [ ] 6. Test both copies end to end (after: 1, 5)
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:318-375`, `:450-474`
  - contract: match raw `Frame` bytes, as `Host` ignores OSC 52: `\x02[gVy` copies the first history line; a script's `printf '\033]52;c;aGk=\007'` arrives unchanged
  - done: `cargo test --lib server::runtime`

## Fresh session
- [ ] 7. Write `docs/decisions/0017-select-and-copy.md` from `git diff` + `PLAN.md`; update 0014 (superseded parts), `docs/architecture.md:26-38`, `:95-140` and the status in `CLAUDE.md:6-9`
  - done: records shipped behavior and deviations from `PLAN.md`; `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

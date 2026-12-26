# Tasks: Pixel size
Status: not started

- [ ] 1. Keep the pane's size and cell size in `Listener`, and answer `CSI 14 t`
  - edit: `src/term.rs`, `src/term/listener.rs`, `src/term/screen.rs` | read: `src/term/listener.rs:84-218`, `src/term/screen.rs:50-100`, `src/term/screen.rs:319-326`
  - contract: `pub struct CellSize { pub width: u16, pub height: u16 }` in `term.rs`, derives as `Size`; 0 is unknown
  - contract: `Listener::resize(&self, Size)` stores and sends `Msg::Resize`; `PaneScreen::new` seeds it (no sender yet), `PaneScreen::resize` calls it after unlocking the terminal
  - contract: `Listener::set_cell(&self, CellSize)` does the same, only on a change
  - contract: `Event::TextAreaSizeRequest(format)` replies, unless a side is 0 or a product overflows `u16`
  - done: `cargo test --lib term::`
- [ ] 2. Add `PaneInput::set_cell`, and test it through a real PTY
  - edit: `src/term/pane.rs`, `src/term/pty.rs` (test) | read: `src/term/pane.rs:74-79`, `src/term/pane.rs:276-291`, `src/term/pty.rs:136-147`
  - contract: `pub fn set_cell(&self, cell: CellSize)`; 80x24 with 10x20 cells answers `CSI 4;480;800 t`, also right after a resize
  - contract: `resize_reaches_the_kernel` also checks `ws_xpixel` and `ws_ypixel`
  - done: `cargo test --lib term::p`

--- session cut: term -> protocol, server, client ---

- [ ] 3. Add the message, and give the panes the active client's cell size
  - edit: `src/protocol.rs`, `src/server/runtime.rs`, `src/server/socket.rs` | read: `src/protocol.rs:11-100`, `src/protocol.rs:174-240`, `src/server/runtime.rs:121-230`, `src/server/runtime.rs:486-515`, `src/server/socket.rs:117-132`
  - contract: `ClientMsg::Cell(CellSize)`, tag 5, width then height as `u16` LE; `VERSION = 4`
  - contract: `ClientInput::set_cell(&self, CellSize)` -> `CoreMsg::Cell(ClientId, CellSize)` -> `Host.cell`, unknown on joining
  - contract: `Core.cell` (also in the test's literal, `runtime.rs:1027`), and `Core::fit_cell(&mut self)` called in `run` after each handled message: on a change of the last client's cell, tells every pane; no client changes nothing
  - contract: `Core::spawn` calls `input.set_cell(self.cell)` beside `set_colours`
  - test: two clients with different cells; the pane's answer follows whichever typed last
  - done: `cargo test --lib protocol && cargo test --lib server::`
- [ ] 4. Send it from the client (after: 3)
  - edit: `src/client/terminal.rs`, `src/client.rs` | read: `src/client/terminal.rs:88-98`, `src/client/terminal.rs:203-225`, `src/client.rs:47-72`
  - contract: `pub(super) fn cell_of(output: impl AsFd) -> CellSize`; an error or a zero gives 0
  - contract: `ClientMsg::Cell` sent right after `greet`, and before `Resize` on each `SIGWINCH`
  - done: `cargo test --lib client`
- [ ] 5. Test the whole path with the real binary (after: 3, 4)
  - edit: `tests/session.rs` | read: `tests/session.rs:493-520`
  - contract: test name contains `pixel`; `host.input.set_cell` on the outer terminal; `CSI 14 t` typed in the session gives the pane's rows (less the bar) and columns times the cell
  - done: `cargo test --test session pixel`

## Fresh session
- [ ] 6. Write `docs/decisions/0037-pixel-size.md` from `git diff` + `PLAN.md`; update `docs/architecture.md` (Terminal, runtime and "Not supported yet", which keeps palette changes and names `CSI 16 t`); move `PLAN.md` to `docs/plans/archive/pixel-size.md` with a `Status: done` line and delete `TASKS.md`
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

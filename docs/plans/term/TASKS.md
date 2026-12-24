# Tasks: term
Status: not started

`CRATE` is `~/.cargo/registry/src/*/alacritty_terminal-0.26.0`.

- [ ] 1. Add the dependencies and define the public types
  - edit: `Cargo.toml`, `src/lib.rs`, `src/term.rs` (new) | read: `src/layout.rs:1-60`
  - contract: `Size { cols: u16, rows: u16 }`; `PaneEvent { Dirty, Title(Option<String>), Bell, Exited(Option<ExitStatus>) }`
  - contract: `PaneOptions { command: Option<(String, Vec<String>)>, cwd: Option<PathBuf>, env: Vec<(String, String)>, scrollback: usize }`; no command means the user's shell
  - contract: `Snapshot { size, cells: Vec<Cell>, cursor: Option<Cursor>, modes: Modes }`, row-major; `Modes { app_cursor, app_keypad, bracketed_paste, focus_events }`
  - contract: `Cell { ch, zerowidth: Option<Box<[char]>>, fg, bg, attrs, width }`; `Color { Default, Indexed(u8), Rgb(u8, u8, u8) }`; `CellWidth { Narrow, Wide, Spacer }`
  - contract: `trait Screen: Send { fn snapshot(&mut self, into: &mut Snapshot); fn resize(&mut self, size: Size); }`; `snapshot` reuses the buffers
  - done: `cargo check --all-targets`
- [ ] 2. Convert cells, colours and attributes
  - edit: `src/term/cell.rs` (new), `src/term.rs` | read: `CRATE/src/term/cell.rs:12-40,125-200`
  - contract: named colours 0-15 become `Indexed`, dim ones their base index, all others `Default`; a leading wide spacer is a `Narrow` blank
  - done: `cargo test term::cell`
- [ ] 3. Add the event listener with the dirty flag
  - edit: `src/term/listener.rs` (new), `src/term.rs` | read: `CRATE/src/event.rs:10-60`, `CRATE/src/event_loop.rs:320-345`
  - contract: `Wakeup` sends `Dirty` only when the flag was clear; `PtyWrite` goes back to the PTY through a `OnceLock<EventLoopSender>`; never blocks, since the terminal may be locked
  - done: `cargo test term::listener`
- [ ] 4. Implement `PaneScreen`, tested by feeding bytes
  - edit: `src/term/screen.rs` (new), `src/term.rs` | read: `CRATE/src/term/mod.rs:387-460,637-710,2362-2415`
  - contract: `snapshot` clears the dirty flag before locking, so later output wakes render again; `resize` clamps, resizes the grid, then sends `Msg::Resize`
  - tests: wide and combining characters, colours, hidden cursor, alternate screen, reflow, 1-column clamp
  - done: `cargo test term::screen`

--- session cut: terminal -> PTY ---

- [ ] 5. Wrap the crate's `Pty`
  - edit: `src/term/pty.rs` (new), `src/term.rs` | read: `CRATE/src/tty/mod.rs:58-95`, `CRATE/src/tty/unix.rs:309-420`
  - contract: delegates `EventedReadWrite` and `EventedPty`; `on_resize` uses `tcsetwinsize` and ignores failure instead of exiting; `Drop` sends `Exited(status)`
  - done: `cargo test term::pty`
- [ ] 6. Add `spawn` and `PaneInput`
  - edit: `src/term/pane.rs` (new), `src/term.rs` | read: `CRATE/src/event_loop.rs:54-85`, `CRATE/src/tty/mod.rs:18-58`
  - contract: `spawn(PaneOptions, Size, impl Fn(PaneEvent) + Send + Sync + 'static) -> io::Result<(PaneInput, PaneScreen)>`, with `drain_on_exit` on
  - contract: `PaneInput::write(&self, impl Into<Vec<u8>>)` skips empty input; dropping `PaneInput` closes the pane
  - tests with `/bin/sh`: echoed input, exit code, `stty size` after a resize, drop ends the child, bad command returns `Err`, a flood queues one `Dirty`
  - done: `cargo test term::pane`

## Fresh session
- [ ] 7. Write `docs/decisions/0007-term-handles.md` and update `docs/architecture.md` from the diff
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

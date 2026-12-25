# Tasks: host modes
Status: not started

- [ ] 1. Let a pane take a paste, with or without markers
  - edit: `src/term.rs`, `src/term/listener.rs`, `src/term/pane.rs` | read: `src/term/pane.rs:17-84`, `src/term/listener.rs:17-42`
  - also edit: `src/term/screen.rs:102-142` (one line: store the flag in `snapshot`)
  - contract: `pub enum Paste { Start, Text(Vec<u8>), End }` in `term`, deriving as `Scroll` does; `PaneInput::paste(&mut self, part: Paste)`; `Listener::bracketed(&self) -> Arc<AtomicBool>`, beside `dirty`
  - contract: `Start` reads the flag once; without brackets `\r\n` and `\n` become `\r`, also when split between two `Text`s
  - done: `cargo test term::`
- [ ] 2. Recognise pastes in `Keys` and carry them to the pane
  - edit: `src/server/core/keys.rs`, `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core/keys.rs:1-131`, `src/server/core.rs:52-76,219-258`, `src/server/runtime.rs:222-242`
  - contract: `Action::Paste(Paste)`; `Effect::Paste { pane: PaneId, part: Paste }`; carried out with `panes.get_mut(&pane)` and `input.paste(part)`
  - contract: `ESC[200~` is checked before the prefix and every mode, anywhere in a read; until `ESC[201~` nothing is a key
  - contract: a trailing partial end marker is held for the next read; in `Mode::Scroll` the paste gives no actions
  - test: prefix, `q` and lone `Esc` inside a paste; end marker split at each byte; keys before and after a paste in one read
  - done: `cargo test server::core`
- [ ] 3. End a paste when its client or pane goes away
  - edit: `src/server/core/keys.rs`, `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core.rs:240-258`, `src/server/runtime.rs:195-215`
  - contract: `Event::Attach(Size)` replaces the `Resize` sent on `CoreMsg::Attach`; it gives `Paste::End` if one was being sent, then resizes
  - contract: `Keys::end_paste(&mut self) -> bool` — true if the pane is owed an `End`; also clears a swallowed paste
  - contract: `Keys::stop_scrolling` becomes `focus_lost`, which also drops the rest of a paste up to its end marker
  - done: `cargo test server::`

--- session cut: core -> render and client ---

- [ ] 4. Mirror cursor-key and keypad modes, and turn host brackets on
  - edit: `src/server/render.rs`, `src/server/render/diff.rs`, `src/server/render/painter.rs` | read: `src/server/render.rs:75-97`, `src/server/render/diff.rs:12-41`, `src/server/render/painter.rs:105-130`
  - contract: `Frame` gains `app_cursor: bool` and `app_keypad: bool`; `paint` sets both after `compose`, from the cached snapshot of the focused pane in `scene` (not `view`), false without one
  - contract: `diff` writes `ESC[?1h`/`ESC[?1l` and `ESC=`/`ESC>` when changed; without a `prev` it writes both and `ESC[?2004h`
  - test: a mode-only change, a focus move between panes with different modes, `forget_frame`; update the exact bytes in `the_first_frame_clears_and_skips_blanks`
  - done: `cargo test server::render`
- [ ] 5. Give the host its modes back on exit
  - edit: `src/client/terminal.rs` | read: `src/client/terminal.rs:12-17`
  - contract: `LEAVE` also has `ESC[?2004l`, `ESC[?1l` and `ESC>`; `ENTER` is unchanged
  - done: `cargo test client::terminal`
- [ ] 6. Test it end to end (after: 3, 5)
  - edit: `tests/session.rs` | read: `tests/session.rs:84-215`
  - contract: a marked paste holding `\x02d` does not detach; host `modes` follow a pane's `ESC[?1h`; all are off after detaching
  - done: `cargo test --test session`

## Fresh session
- [ ] 7. Write `docs/decisions/0018-host-modes.md` from `git diff` + `PLAN.md`
  - edit: also `docs/architecture.md` (Keys, `PaneInput`), and point the deferrals in ADRs 0009, 0010 and 0014 to 0018
  - done: records shipped behavior and deviations from `PLAN.md`; verify from `CLAUDE.md` passes

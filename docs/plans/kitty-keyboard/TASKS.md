# Tasks: kitty keyboard protocol
Status: not started

- [ ] 1. Track the flags a program asks for
  - edit: `src/term.rs`, `src/term/screen.rs` | read: `src/term.rs:194-201`, `src/term/screen.rs:55-66`, `src/term/screen.rs:284-296`, `src/term/screen.rs:510-526`
  - contract: `kitty_keyboard: true` in the backend `Config`; `Modes.keyboard: u8`, the protocol's flags (1, 2, 4, 8, 16), from `TermMode` bits 18 to 22
  - tests: `keyboard_flags_follow_the_program`: push, set, pop, and the alternate screen having its own; extend the literal in `hidden_cursor_and_modes`
  - done: `cargo test term::screen`

--- session cut: term -> render ---

- [ ] 2. Send them to the host
  - edit: `src/server/render.rs`, `src/server/render/diff.rs`, `src/server/render/viewer.rs` | read: `src/server/render.rs:112-129`, `src/server/render/diff.rs:49-71`, `src/server/render/diff.rs:205-280`, `src/server/render/viewer.rs:37-44`, `src/server/render/viewer.rs:200-216`
  - contract: `Frame.keyboard: u8`, copied by `fit`; `write_modes` appends `\x1b[={flags};1u` — on change, and always without a `prev`
  - tests: extend `a_change_of_mode_alone_is_sent` and `the_modes_are_kept`; full-frame expectations gain the sequence
  - done: `cargo test server::render`
- [ ] 3. Take them from the focused pane, and reset on leaving
  - edit: `src/server/render.rs`, `src/server/render/painter.rs`, `src/client/terminal.rs` | read: `src/server/render.rs:29-52`, `src/server/render.rs:96-110`, `src/server/render/painter.rs:130-146`, `src/server/render/painter.rs:324-375`, `src/client/terminal.rs:13-20`
  - contract: `Scene.legacy_keys: bool`, false in `From<&Workspace>`; `frame.keyboard` is 0 if it is set or no pane is focused; `LEAVE` has `\x1b[=0;1u` before `?1049l`
  - tests: extend `modes_follow_the_focused_pane`, with `legacy_keys` too
  - done: `cargo test server::render::painter && cargo test client::terminal`

--- session cut: render -> core ---

- [ ] 4. Read kitty keys as legacy bytes
  - edit: `src/server/core/kitty.rs` (new), `src/server/core.rs` (only `mod kitty;`) | read: `src/server/core/bindings.rs:119-149`, `src/server/core/keys.rs:425-447`
  - contract: `pub(super) enum Read { Legacy(Vec<u8>), Silent }`; `pub(super) fn read(input: &[u8]) -> Option<(Read, usize)>` — `None`: not a kitty key, or no legacy form
  - forms: `CSI code[:shifted[:base]][;mods[:event][;text]] u`; `CSI 1;mods[:event] A-D`; `CSI 5|6;mods[:event] ~`. Mask Caps Lock (64) and Num Lock (128) out of `mods - 1`; plain legacy arrows stay `None`
  - `Silent`: event 3, and codes 57358-57360 and 57441-57454. `Legacy`: Esc, Enter, Tab, Backspace, Space, arrows, pages, text, `Ctrl-a..z`, `Ctrl-Space`, keypad digits, Enter, arrows and pages
  - shifted text: the shifted code, else the text field, else ASCII uppercase of a letter, else `None`; Shift+Enter is `\r`. `None` for Alt, Super, Ctrl+Shift, `Ctrl-i` and `Ctrl-m`
  - tests: one table of input, result and length, with trailing bytes, cut sequences and overflowing numbers
  - done: `cargo test core::kitty`
- [ ] 5. Use it in every key mode
  - edit: `src/server/core/keys.rs` | read: `src/server/core/keys.rs:182-282`, `src/server/core/keys.rs:351-360`
  - contract: split the match in `keys` into `fn key(&mut self, actions: &mut Vec<Action>, input: &[u8]) -> usize`; outside `Normal`, give it the `Legacy` bytes alone and skip the kitty key's own length, or nothing if it returned 0 (repeat reads it again)
  - contract: `Silent` outside `Normal` is skipped before `stop_browsing`, with no change of mode; in `Normal`, everything up to the prefix, raw or kitty, is sent unchanged
  - tests: `ESC[98;5u` then `d`; a release of `Ctrl-b` keeps the prefix; `ESC[27u` leaves scroll mode and search; Enter and Backspace in search; a kitty key after repeat and browse reaches the pane unchanged; `ESC[13;2u` passes in `Normal`
  - done: `cargo test core::keys`
- [ ] 6. Ask for legacy keys while emaki reads them
  - edit: `src/server/core/keys.rs`, `src/server/core.rs` | read: `src/server/core/keys.rs:308-327`, `src/server/core.rs:576-617`
  - contract: `pub(super) fn reads_keys(&self) -> bool`, true in `Prefix`, `Scroll`, `Search` and `Help`; `scene.legacy_keys = self.keys.reads_keys()` — without a bar, the prefix now draws too
  - tests: `legacy_keys` through prefix, repeat, scroll and help, with the bar off
  - done: `cargo test server::core`
- [ ] 7. Test it from program to host
  - edit: `tests/session.rs` | read: `tests/session.rs:181-185`, `tests/session.rs:244-260`, `tests/session.rs:341-369`
  - contract: `kitty_keys_reach_the_pane_and_the_prefix_still_works`: `printf '\033[>1u'` gives the host `keyboard: 1`; `cat -v` shows `^[[13;2u` as typed; `ESC[98;5u` then `d` detaches with `Modes::default()`
  - done: `cargo test --test session kitty_keys`

## Fresh session
- [ ] 8. Write `docs/decisions/0035-kitty-keyboard.md` from `git diff` + `PLAN.md`, and update `docs/architecture.md`
  - read: `docs/decisions/0018-host-modes.md`, `docs/architecture.md:171-190`, `docs/architecture.md:222-232`
  - contract: record the backend's push limit and the unreported `CSI = u` flags as consequences
  - done: ADR records shipped behaviour and deviations; `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

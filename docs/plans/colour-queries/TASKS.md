# Tasks: Colour query replies
Status: not started

- [ ] 1. Add the `Colours` type
  - edit: `src/term/colours.rs` (new), `src/term.rs` | read: `src/term.rs:1-60`
  - contract: `pub struct Rgb { pub r: u8, pub g: u8, pub b: u8 }`; `pub enum ColourId { Foreground, Background, Cursor, Palette(u8) }`; `Colours: Clone + Default + PartialEq`
  - contract: `Colours::set(&mut self, ColourId, Rgb)`; `Colours::get(&self, ColourId) -> Option<Rgb>` — 16-255 computed; cursor falls back to foreground
  - done: `cargo test term::colours`
- [ ] 2. Answer `Event::ColorRequest` in the listener, or keep it until the colours are known
  - edit: `src/term/listener.rs`, `src/term/pane.rs` | read: `src/term/listener.rs:16-107`, `src/term/pane.rs:20-29,56-80,142-173`
  - contract: `Listener` shares `Arc<Mutex<Queries>>` (colours + pending `(ColourId, formatter, Instant)`); index 0-255 palette, `NamedColor::{Foreground, Background, Cursor}` = 256-258, others ignored
  - contract: `PaneInput::set_colours(&self, colours: &Colours)` — answers pending under 1 s old, drops older; cap 64
  - done: `cargo test term::pane` (new: a script's OSC 11 query is answered, both asked before and after `set_colours`)

--- session cut: term -> server ---

- [ ] 3. Add the query and the reply filter
  - edit: `src/server/host.rs` (new), `src/server.rs` | read: `src/server.rs:1-7`
  - contract: `pub const QUERY: &[u8]` — OSC 10, 11, 12, then `4;n` for 0-15, one sequence each, `?`, ended by `ESC \`
  - contract: `Replies::default()`; `Replies::take(&mut self, input: Vec<u8>, colours: &mut Colours) -> Vec<u8>` returns what was typed, in order
  - contract: takes `rgb:` and `rgba:` with 1-4 hex digits per channel, scaled to 8 bits, ended by BEL or `ESC \`; anything else passes unchanged
  - contract: holds a cut reply from `ESC ]` + digit, up to 64 bytes, then lets it go; all 19 answered → passes everything
  - done: `cargo test server::host` (every split point of a reply between typed text; `ESC ]` alone passes)
- [ ] 4. Send `QUERY` with a client's first frame
  - edit: `src/server/render/viewer.rs` | read: `src/server/render/viewer.rs:79-100,213-252`
  - contract: `Viewer::send` appends it after `diff` and before a copy or bell, only while `shown` is `None`
  - done: `cargo test server::render::viewer`
- [ ] 5. Filter client input and give the colours to the panes (after: 2, 3)
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:184-223,245-299,328-347,417-447`
  - contract: `Core` gains `colours: Colours` and `replies: HashMap<ClientId, Replies>`, added in `join`, removed in `leave` and `drop_active`
  - contract: `CoreMsg::Input` filters first; nothing left → no `Core::input`; colours changed → `set_colours` on every pane; `spawn` sets them on a new pane
  - done: `cargo test server::runtime` (new: a reply reaches a pane's query, is not typed, does not activate its client)
- [ ] 6. Test it end to end (after: 4, 5)
  - edit: `tests/session.rs` | read: `tests/session.rs:138-160,255-271,372-387`
  - contract: the host pane gets `set_colours` before attaching; a script in the session prints the OSC 11 reply; the prompt shows no stray reply
  - done: `cargo test --test session colour`

## Fresh session
- [ ] 7. Write `docs/decisions/0032-colour-queries.md` from `git diff` + `PLAN.md`, and update `docs/architecture.md:166-167` and its module list (`:229-239`)
  - read: `docs/decisions/0031-cursor-shape.md`, `docs/decisions/0009-core-behaviour.md:28-33`
  - contract: note that ADR 0009's "input bytes reach panes unchanged" now excepts colour replies
  - done: records shipped behaviour and deviations from `PLAN.md`; the verify command in `CLAUDE.md` passes

# Tasks: search in scroll mode
Status: not started

`search.rs` is `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/alacritty_terminal-0.26.0/src/term/search.rs`.

- [ ] 1. Search and jump in the terminal
  - edit: `src/term.rs`, `src/term/screen.rs`; one-line stubs in the test fakes at `src/server/render/painter.rs:191,204` and `src/server/render/worker.rs:239` | read: `src/term.rs:70-117,239-246`, `src/term/screen.rs:1-50,217-275,565-600`, `search.rs:119-222`
  - contract: `Screen::search(&mut self, text: &str)` — stores `RegexSearch` in `PaneScreen`, then does `Scroll::MatchUp`; empty text does nothing
  - contract: `Scroll::MatchUp`, `Scroll::MatchDown` — `search_next(.., Direction::Left | Right, Side::Left, None)` from one cell past the cursor (`Point::sub`/`add`, `Boundary::None`), then `vi_goto_point(*match.start())`; no pattern does nothing
  - contract: `fn escape(text: &str) -> String` — backslash only before ``\.+*?()|[]{}^$#&-~``; `\<` is a word boundary
  - contract: `Scroll::Stop` and `Copy` drop the pattern
  - done: `cargo test term::screen` (new: up, down, wrap-around, literal `a.b`, case, wide character, match across a wrapped line, extends a selection)
- [ ] 2. Report and draw a failed search
  - edit: `src/term.rs`, `src/term/screen.rs`, `src/server/render/compose.rs` | read: `src/term.rs:125-133`, `src/term/screen.rs:195-202,515-530`, `src/server/render/compose.rs:97-130,525-565`
  - contract: `ScrollPosition.missed: bool` — true after a search without a match, until the next step
  - contract: the label becomes `no match [offset/history]`; plain label if that does not fit
  - done: `cargo test position && cargo test term::screen`
- [ ] 3. Highlight the matches in view (after: 1)
  - edit: `src/term/screen.rs` | read: `src/term/screen.rs:153-187`, `search.rs:618-680`
  - contract: `fn matches_in_view(term: &Term<Listener>, regex: &mut RegexSearch) -> Vec<Match>` — `RegexIter` from `line_search_left` of the view's top to `line_search_right` of its bottom, each at most 100 lines outside
  - contract: `snapshot` sets `fg: Indexed(0)`, `bg: Indexed(3)` on matched cells, before the selection flips `inverse`; only while scrolling
  - done: `cargo test term::screen`

--- session cut: term -> server ---

- [ ] 4. Carry a query to the screen
  - edit: `src/server/render/worker.rs`, `src/server/render/painter.rs` | read: `src/server/render/worker.rs:33-80,220-245,335-345`, `src/server/render/painter.rs:72-77`
  - contract: `RenderMsg::Search(PaneId, String)`; `Painter::search(&mut self, pane: PaneId, text: &str)` — marks stale, requests a frame
  - done: `cargo test server::render::worker`
- [ ] 5. Read the prompt's keys and route the query (after: 4)
  - edit: `src/server/core/keys.rs`, `src/server/core.rs`, `src/server/runtime.rs` | read: `src/server/core/keys.rs:18-60,133-145,177-300,305-318,334-395`, `src/server/core.rs:69-100,590-610`, `src/server/runtime.rs:240-246`
  - contract: `Mode::Search` and `Keys.query: String`, cleared on `/`; `scrolling()` is true, `bar_mode()` is `Scroll`, `start_paste` goes `Nowhere`
  - contract: `Keys::prompt(&self) -> Option<&str>` — `Some` only in `Mode::Search`
  - contract: printable UTF-8 is appended; `0x7f`/`0x08` pop, `0x15` clears, `\r` submits, lone `ESC` cancels; other keys are swallowed whole by `key_len`
  - contract: `Action::Search(String)` -> `Effect::Search { pane: PaneId, text: String }` -> `RenderMsg::Search`; mode returns to `Scroll`
  - contract: in `scroll_binding`, `n` = `MatchUp`, `N` = `MatchDown`; `/` is handled in the `Mode::Scroll` arm
  - done: `cargo test server::core`
- [ ] 6. Draw the prompt
  - edit: `src/server/render.rs`, `src/server/render/prompt.rs` (new), `src/server/render/compose.rs` | read: `src/server/render/hint.rs:1-45`, `src/server/render.rs:24-43,80-125`, `src/server/render/compose.rs:20-48`, `src/server/render/bar.rs:186-215`
  - contract: `Scene.prompt: Option<String>` (kept by `shifted`)
  - contract: `draw_prompt(query: &str, accent: Color, into: &mut Frame)` — blanks the frame's last row, writes `/query`, puts `into.cursor` after it; too long shows the end; called after `draw_bar`
  - done: `cargo test server::render`
- [ ] 7. Put the prompt in the scene and the key in the bar (after: 5, 6)
  - edit: `src/server/core.rs`, `src/server/render/bar.rs` | read: `src/server/core.rs:505-535`, `src/server/render/bar.rs:171-184,308-325`
  - contract: `scene.prompt = self.keys.prompt().map(String::from)`; bar says `SCROLL  v select  / search  y copy  q quit`
  - done: `cargo test server::core && cargo test server::render::bar`
- [ ] 8. Test it through the server, and time a miss
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:468-520`
  - contract: with `line1.`..`line60.`, `\x02[/line7.\r` shows `line7.`; a missing word shows `no match`; `q` returns to live output
  - contract: time one miss over 10,000 full lines in a release build (throwaway test, not kept); note the figure here for the ADR
  - done: `cargo test server::runtime`

## Fresh session
- [ ] 9. Write `docs/decisions/0023-search.md` from `git diff` + `PLAN.md`; update `docs/architecture.md:26-47` (Keys) and the "no search" lines in ADRs 0014 (line 43) and 0017 (line 48) with a link
  - done: records shipped behaviour, the timing and deviations from `PLAN.md`; verify from `CLAUDE.md` passes

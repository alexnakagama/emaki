# Tasks: hyperlinks
Status: not started

- [ ] 1. Add `Link` and carry it on cells
  - edit: `src/term/link.rs` (new), `src/term.rs`, `src/term/cell.rs` | read: `src/term.rs:1-30`, `src/term.rs:224-248`, `src/term/cell.rs:1-31`
  - also edit: `src/server/render/compose.rs:167-174`, where `..*cell` stops compiling; use `..cell.clone()`
  - contract: `#[derive(Debug, Clone, PartialEq, Eq)] pub struct Link(Hyperlink)`; `pub fn id(&self) -> &str`, `pub fn uri(&self) -> &str`; `#[cfg(test)] pub(crate) fn new(id: &str, uri: &str) -> Self`
  - contract: `Cell.link: Option<Link>`, `None` by default; `convert` fills it from `cell.hyperlink()`, spacers too
  - done: `cargo test term::cell::tests`
- [ ] 2. Test links through a real screen
  - edit: `src/term/screen.rs` | read: `src/term/screen.rs:405-475`
  - contract: with and without `id=`; two cells of one link are equal; none after the closing `OSC 8 ; ;`; a URI with `;` is kept whole
  - done: `cargo test term::screen::tests`

--- session cut: term -> render ---

- [ ] 3. Write the OSC 8 encoder
  - edit: `src/server/render/link.rs` (new), `src/server/render.rs` | read: `src/server/render/style.rs:1-60`, `src/term/link.rs`
  - contract: `pub(super) const CLOSE: &[u8] = b"\x1b]8;;\x1b\\"`; `pub(super) fn open(link: &Link) -> Option<Vec<u8>>` gives `ESC ] 8 ; id=<id> ; <uri> ESC \`, or `None` for links `PLAN.md` says are not sent
  - done: `cargo test server::render::link::tests`
- [ ] 4. Emit links in the diff
  - edit: `src/server/render/diff.rs` | read: `src/server/render/diff.rs:83-113`, `src/server/render/diff.rs:143-196`, `src/server/render/diff.rs:252-263`
  - contract: `draw_changes` tracks the current cell's `Option<&Link>`; on change writes the new link, or `CLOSE` if one is open and the next is none or not sent; closes at its end if open; stops opening past `MAX_LINKS = 4 << 20` bytes
  - tests: neighbours share one opening; link to link; link to plain; a link-only change redraws; closed before `RESET`; a refused link after an open one closes it; the limit; bytes without links unchanged
  - done: `cargo test server::render::diff::tests`
- [ ] 5. Close a link when leaving the host terminal (independent)
  - edit: `src/client/terminal.rs` | read: `src/client/terminal.rs:12-19`
  - contract: `LEAVE` has `\x1b]8;;\x1b\\` right after `\x1b[?2026l`, for an update cut short; extend its comment
  - done: `cargo test client::terminal::tests`
- [ ] 6. Test a link end to end
  - edit: `tests/session.rs` | read: `tests/session.rs:180-205`, `tests/session.rs:371-386`
  - contract: in a pane, `printf '\033]8;id=a;https://example.com\033\\link\033]8;;\033\\\n'`; wait until the host's cells with a `Link` spell `link`, with that id and URI
  - done: `cargo test --test session link`

## Fresh session
- [ ] 7. Write `docs/decisions/0033-hyperlinks.md` from `git diff` + `PLAN.md`; update `docs/architecture.md:63-69` (the modifier for clicking links), `:169-170` (no longer unsupported) and `:221-225` (diff bullet)
  - read: `docs/decisions/0031-cursor-shape.md`
  - done: records shipped behaviour and deviations from `PLAN.md`; verify passes: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

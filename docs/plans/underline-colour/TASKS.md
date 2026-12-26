# Tasks: underline colour
Status: not started

- [ ] 1. Carry the underline colour in `Attrs`
  - edit: `src/term.rs`, `src/term/cell.rs`, `src/server/render/style.rs` (only the full literal in the test at 82-90) | read: `src/term.rs:262-281`, `src/term/cell.rs:19-41`, `src/term/cell.rs:69-88`, `src/term/cell.rs:122-133`
  - contract: `Attrs.underline_color: Color`; `fn attrs(cell: &GridCell) -> Attrs`, from `cell.underline_color()` — `Color::Default` if unset or not underlined
  - tests: in `cell.rs`, set, unset, and set without an underline (`GridCell::set_underline_color`); move `attributes` to the new signature
  - done: `cargo test term::cell`
- [ ] 2. Write it to the host
  - edit: `src/server/render/style.rs` | read: `src/server/render/style.rs:7-48`, `src/server/render/style.rs:95-111`
  - contract: `write_style` signature unchanged; after the `4…` code, `;58:5:n` or `;58:2::r:g:b` — nothing for `Default` or no underline
  - tests: `underline_colors`, with indexed 1 and 200, RGB, default, and a colour without an underline
  - done: `cargo test render::style`
- [ ] 3. Test it from program to host
  - edit: `src/term/screen.rs`, `tests/session.rs` | read: `src/term/screen.rs:466-473`, `tests/session.rs:388-416`
  - contract: screen test `underline_colors` feeds `58;5;n`, `58:2::r:g:b`, then `59`; session test `an_underline_colour_of_a_pane_reaches_the_host` prints an RGB curly underline and finds it in `host.screen`
  - done: `cargo test underline_colo`

## Fresh session
- [ ] 4. Write `docs/decisions/0034-underline-colour.md` from `git diff` + `PLAN.md`, and update `docs/architecture.md`
  - read: `docs/decisions/0033-hyperlinks.md`, `docs/architecture.md:171-172`, `docs/architecture.md:226-230`
  - contract: drop underline colour from "Not supported yet"
  - done: ADR records shipped behaviour and deviations; `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

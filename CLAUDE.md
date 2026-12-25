# emaki

A terminal multiplexer in Rust with niri-style scrollable tiling. It is meant as a
daily tmux replacement for the author and for other people, used mostly locally.

Status: early development. One session of workspaces, each a strip of side-by-side columns of
stacked panes, runs behind a socket and survives detaching. Pane history can be read, selected
and copied in scroll mode, `config.toml` sets keys and defaults, and the strip slides when its view moves.
`docs/architecture.md` describes the design.

## Stack

- Rust, edition 2024. One package, `emaki-mux`; its library and binary are both `emaki`.
- Platforms: Linux and macOS. No Windows support for now.

## Commands

- Build: `cargo build`
- Run: `cargo run`
- Test: `cargo test`
- Typecheck: `cargo check --all-targets`
- Format: `cargo fmt`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Verify (all must pass): `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

## Hard rules

- `layout` is pure: no I/O, no async, no clock, no terminal types.
- Only `term` may import `alacritty_terminal`.
- The server's core thread never locks a terminal; that work goes to the render thread.
- Opening, closing or focusing a column never resizes the other columns.
- The client holds no session state; the server owns PTYs, layout and scrollback.

## Workflow

- Plan before large changes, and keep diffs small.
- Write tests with the change and run them.
- Run verify before declaring work done.
- Don't commit unless asked.
- Record non-obvious design choices as a short ADR in `docs/decisions/`.

## Docs

- [Architecture](docs/architecture.md)
- [Conventions](docs/conventions.md)
- [Decisions](docs/decisions/)

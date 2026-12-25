# emaki

A terminal multiplexer in Rust with split-tree tiling. It is meant as a
daily tmux replacement for the author and for other people, used mostly locally.

Status: early development. Named sessions of workspaces, each a binary split tree of panes,
run behind their own sockets and survive detaching. Pane history can be read, selected
and copied in scroll mode, and `config.toml` sets keys and defaults.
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
- Opening a pane resizes only the pane it splits, closing one only the other side of its split, and focusing none, except that ending a zoom resizes the pane that was zoomed.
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

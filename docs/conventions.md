# Conventions

Starting conventions; revise them as real code appears.

## Modules

- Respect the boundaries in [architecture.md](architecture.md). `layout` depends on no other emaki module.
- Keep `main.rs` thin; logic lives in the library so tests can reach it.

## Errors

- Return `Result` for anything that can fail at runtime (I/O, PTYs, sockets, config).
- No `unwrap()` or `expect()` outside tests, unless an invariant guarantees success; say which in the `expect` message.
- A failing pane must not take down the server.
- Always restore the host terminal on exit, including on panic.

## Testing

- Unit tests sit beside the code in `#[cfg(test)] mod tests`.
- Test `layout` exhaustively: it is pure, so no mocks are needed.
- Test `term` by feeding it bytes and checking the resulting grid.
- Client/server tests go in `tests/`.

## Dependencies

- Add one only when it is needed, and explain non-obvious choices in an ADR.

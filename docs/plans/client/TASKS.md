# Tasks: client, socket and protocol
Status: not started

- [ ] 1. Let two threads share a client, and `wait` borrow the server
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:27-132`
  - contract: `Client::split(self) -> (ClientInput, Receiver<ToClient>)`; `ClientInput` has `input`, `resize`, `ack` and detaches on drop; `Server::wait(&self)`
  - done: `cargo test server::runtime`
- [ ] 2. Add the messages and their encoding
  - edit: `src/protocol.rs` (new), `src/lib.rs` | read: `src/term.rs:20-25`
  - contract: `ClientMsg { Hello { version: u32, size: Size }, Input(Vec<u8>), Resize(Size), Ack }`, `ServerMsg { Version(u32), Frame(Vec<u8>), Detached, Exited }`; each has `write(&self, &mut impl Write) -> io::Result<()>` and `read(&mut impl Read) -> io::Result<Option<Self>>`; `None` is a clean EOF, bad tags and lengths are `InvalidData`
  - done: `cargo test protocol`
- [ ] 3. Find and secure the socket directory
  - edit: `src/protocol/dir.rs` (new), `src/protocol.rs`, `Cargo.toml`
  - contract: `runtime_dir() -> io::Result<PathBuf>` over a testable `secure(&Path) -> io::Result<()>`
  - done: `cargo test protocol::dir`
- [ ] 4. Serve connections (after: 1, 2)
  - edit: `src/server/socket.rs` (new), `src/server.rs` | read: `src/server/render/worker.rs:12-26`
  - contract: `serve(UnixListener, Arc<Server>) -> io::Result<()>` returns when the session ends and `Exited` is written; a disconnect detaches; writes time out after 5 s
  - done: `cargo test server::socket`
- [ ] 5. Add the server process (after: 3, 4)
  - edit: `src/server/daemon.rs` (new), `src/server.rs` | read: `src/term.rs:40-50`
  - contract: `run(dir: &Path, options: PaneOptions, size: Size) -> io::Result<()>`; lock, unlink stale socket, bind, serve, unlink; returns `Ok` if another server holds the lock
  - done: `cargo test server::daemon`

--- session cut: server -> client ---

- [ ] 6. Guard the host terminal
  - edit: `src/client/terminal.rs` (new), `src/client.rs` (new), `src/lib.rs`
  - contract: `Terminal::enter() -> io::Result<Terminal>` sets raw mode and the alternate screen; drop and a panic hook restore both, plus cursor, style and synchronized output; `size()` treats 0x0 as 80x24
  - done: `cargo test client::terminal`
- [ ] 7. Connect, or start the server (after: 5)
  - edit: `src/client/connect.rs` (new), `src/client.rs`
  - contract: `connect(dir: &Path, size: Size) -> io::Result<UnixStream>`; retries for 5 s, starts a server again if the last one exited, names `server.log` on failure
  - done: `cargo test client::connect`
- [ ] 8. Run the client (after: 6, 7)
  - edit: `src/client.rs`, `Cargo.toml`
  - contract: `run(dir: &Path) -> io::Result<End>`, `End { Detached, Exited, Lost }`; main thread writes frames then acks, others forward stdin and signals through one `Mutex<UnixStream>`; non-tty and nested runs fail before a server starts
  - done: `cargo test client`
- [ ] 9. Wire up the binary
  - edit: `src/main.rs`
  - contract: no arguments runs the client, `server <cols> <rows>` the daemon, `--version` prints it, anything else exits 2; the reason for ending is printed after the terminal is restored
  - done: `cargo run -- --version`
- [ ] 10. Test the real binary end to end
  - edit: `tests/session.rs` (new) | read: `src/term/pane.rs:125-165`
  - contract: hosts `emaki` in `term::spawn` with its own `XDG_RUNTIME_DIR` and an empty `EMAKI` (counts as unset); covers typing, detach and reattach, two clients starting at once, shell exit, and terminal restore
  - done: `cargo test --test session`

## Fresh session
- [ ] 11. Write `docs/decisions/0011-client-and-socket.md`; update `docs/architecture.md` and the stale status line in `CLAUDE.md`
  - done: records shipped behaviour and deviations from the plan

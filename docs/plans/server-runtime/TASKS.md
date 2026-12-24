# Tasks: server runtime
Status: not started

- [ ] 1. Add the frame pacer
  - edit: `src/server/render/pacer.rs` (new), `src/server/render.rs` | read: `src/server/render.rs:1-50`
  - contract: `Pacer::{request(&mut self), acked(&mut self), reset(&mut self), drawn(&mut self, now: Instant, sent: bool), wait(&self, now: Instant) -> Option<Duration>}`
  - `wait`: zero means draw now, `None` means nothing to draw or an ack is due; 8 ms between draws
  - done: `cargo test --lib server::render::pacer`
- [ ] 2. Add the painter: scene, panes, stale flags, last frame
  - edit: `src/server/render/painter.rs` (new), `src/server/render.rs` | read: `src/server/render/compose.rs:15-33`, `src/server/render/diff.rs:16-41`, `src/term.rs:52-60,145-149`
  - contract: `Painter::{open(PaneId, Box<dyn Screen>), close(PaneId), resize(PaneId, Size), dirty(PaneId) -> bool, set_scene(Scene), forget_frame(), paint(&mut self, out: &mut Vec<u8>)}`
  - new and resized panes start stale; `dirty` returns whether the pane is in view; unknown ids are ignored
  - done: `cargo test --lib server::render::painter` (counts fake-screen copies: visible and stale only)
- [ ] 3. Add the render thread's loop (after: 1, 2)
  - edit: `src/server/render/worker.rs` (new), `src/server/render.rs`
  - contract: `enum RenderMsg { Open(PaneId, Box<dyn Screen>), Close(PaneId), Resize(PaneId, Size), Dirty(PaneId), Scene(Scene), Attach(ClientId, Sender<ToClient>), Detach(ClientId), Ack(ClientId), Exit }`
  - contract: `pub enum ToClient { Frame(Vec<u8>), Detached, Exited }`, `pub struct ClientId(u64)`, `fn run(messages: Receiver<RenderMsg>)`
  - drain queued messages before drawing; a failed send drops the client
  - done: `cargo test --lib server::render::worker` (no second frame before an ack, then only the newest state)

--- session cut: render -> runtime ---

- [ ] 4. Add the core thread and carry out effects
  - edit: `src/server/runtime.rs` (new), `src/server.rs` | read: `src/server/core.rs:14-71,152-182`, `src/term/pane.rs:15-47`
  - contract: `pub fn start(options: PaneOptions, size: Size) -> io::Result<Server>`, `Server::wait(self)`
  - contract: `enum CoreMsg { Attach(ClientId, Size, Sender<ToClient>), Input(ClientId, Vec<u8>), Resize(ClientId, Size), Detach(ClientId), PaneExited(PaneId), Shutdown }`
  - a failed spawn queues `PaneExited`; pane `Dirty` goes straight to render; stop if render is gone
  - done: `cargo test --lib server::runtime` (a shell that exits ends `wait`; so does a missing program)
- [ ] 5. Add the client handle: attach, detach, replace
  - edit: `src/server/runtime.rs` | read: `src/term/testing.rs:10-33`
  - contract: `Server::attach(&self, size: Size) -> Client`; `Client::{input(&self, Vec<u8>), resize(&self, Size), ack(&self), recv_timeout(&self, Duration) -> Result<ToClient, RecvTimeoutError>}`
  - `ack` goes straight to render; dropping `Client` sends `CoreMsg::Detach`
  - done: `cargo test --lib server::runtime` (after a detach and a new attach, `Host` shows the earlier output)
- [ ] 6. Test whole sessions through `Host`
  - edit: `src/server/runtime.rs` | read: `src/term/pane.rs:86-147`
  - cases: typed text is echoed; `Ctrl-b c` shows two columns; typing works beside a flooding pane; `Ctrl-b x` on the last pane gives `Exited`
  - done: `cargo test --lib server::runtime`

## Fresh session
- [ ] 7. Write `docs/decisions/0010-server-runtime.md` and update `docs/architecture.md:3-5,58-83` from the diff
  - done: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`, and the ADR records deviations from this plan

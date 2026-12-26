# Tasks: several clients on one session
Status: not started

- [ ] 1. Add a client's side of rendering: its size, pacer, last frame and pending output
  - edit: `src/server/render/viewer.rs` (new), `src/server/render.rs` | read: `src/server/render/worker.rs:54-63,151-174`, `src/server/render.rs:110-139`, `src/server/render/pacer.rs:9-50`
  - contract: `fn fit(frame: &Frame, size: Size, into: &mut Frame)` — crop/pad top left; a cut wide character becomes blank; cursor outside → `None`; modes kept
  - contract: `struct Viewer { id, sender, size, pacer, shown: Option<Frame>, spare: Frame, copied: Option<String>, rung: bool }`, `fn send(&mut self, frame: &Frame, now: Instant) -> bool` — false if the client is gone
  - done: `cargo test --lib server::render::viewer`
- [ ] 2. Make `Painter` compose only, with no notion of what a client shows
  - edit: `src/server/render/painter.rs`, `src/server/render/worker.rs` | read: `src/server/render/painter.rs:22-178,262-276,319-376,493-500`
  - contract: `fn paint(&mut self, now: Instant) -> &Frame`; drop `shown`; `forget_frame` → `fn reset(&mut self)`, ends the slide only; painting twice at one `now` gives equal frames
  - contract: worker holds `Option<Viewer>` for now; test rigs diff against their own last frame
  - done: `cargo test --lib server::render`
- [ ] 3. Let the worker serve many viewers (after: 2)
  - edit: `src/server/render/worker.rs`, `src/server/runtime.rs` | read: `src/server/render/worker.rs:35-220,303-356`, `src/server/runtime.rs:204-216,314-319`
  - contract: `RenderMsg::Attach(ClientId, Size, Sender<ToClient>)` adds a viewer and makes it active; new `ClientSize(ClientId, Size)` and `Active(ClientId)`
  - contract: `reset` only when the first viewer joins; compose once per tick if any is due; wait is the least of all; `Exit` tells all; `Copy` → active, `Bell` → all
  - contract: runtime stays single-client here by sending `Detach(old)` before `Attach`
  - tests: a viewer that never acks does not stop another; two sizes get fitted frames; a copy reaches only the active one
  - done: `cargo test --lib server::render::worker && cargo test --lib server::runtime`

--- session cut: render -> core/runtime ---

- [ ] 4. Expose whether input is incomplete
  - edit: `src/server/core.rs`, `src/server/core/keys.rs` | read: `src/server/core/keys.rs:54-75,335-349`, `src/server/core.rs:192-200,697-708`
  - contract: `State::mid_input(&self) -> bool` — `pasting.is_some() || !held.is_empty()`; reword the `Event::Attach` doc to "another client became the active one"
  - done: `cargo test --lib server::core`
- [ ] 5. Keep several clients in the runtime (after: 3, 4)
  - edit: `src/server/runtime.rs` | read: `src/server/runtime.rs:19-57,180-319,373-434,595-634`
  - contract: `Server::attach(&self, size: Size, takeover: bool) -> Client`; `CoreMsg::Attach` gains the `bool`; pass `true` in `socket.rs:93` until task 6
  - contract: `Core { clients: Vec<(ClientId, Size)>, view: Size, waiting: Vec<(ClientId, Vec<u8>)>, .. }`, last client = active; `start`'s size is the first `view`
  - contract: Input → hold in `waiting` if `mid_input()` and not active; else activate (`RenderMsg::Active`), apply, then `settle()`; flush `waiting` in order once input is complete
  - contract: `settle()` applies `Event::Resize` if the active client's size ≠ `view`; never call it inside `carry_out`, where a later `Draw` would restore the old scene
  - contract: `Resize` stores the size, sends `ClientSize`, then `settle()`; `Detach` drops that client's `waiting`, and applies `Event::Attach(next size)` if it was active and others remain
  - contract: `Effect::Detach` removes the active client only; joining mid-input inserts below the active one, with `RenderMsg::Active` naming the old one again
  - tests: both see output; typing in the other resizes; prefix `d` leaves the other attached; a split paste is not mixed with typing; leaving mid-paste frees held input; takeover detaches all
  - done: `cargo test --lib server::runtime`

--- session cut: runtime -> protocol/CLI ---

- [ ] 6. Carry the takeover choice in the handshake (after: 5)
  - edit: `src/protocol.rs`, `src/server/socket.rs`, `src/client.rs`, and the `Hello` in the test at `src/server/daemon.rs:101` | read: `src/protocol.rs:11-90,199-212`, `src/server/socket.rs:75-93,172-186,273-294`, `src/client.rs:42-51,97-104,190-215`
  - contract: `VERSION = 3`; `Hello { version: u32, size: Size, takeover: bool }`, last byte 0 or 1, others invalid; `client::run(dir: &Path, name: &Name, takeover: bool)`
  - contract: `main.rs:70` passes `false`; `a_new_client_replaces_the_old_one` becomes one test for joining and one for takeover
  - done: `cargo test --lib -- protocol client server::socket server::daemon`
- [ ] 7. Add the flag
  - edit: `src/main.rs` | read: `src/main.rs:11-46,68-77`
  - contract: `emaki [-d] [<session>]`, also `--detach-others`; update `USAGE`; `-d ls` fails as a reserved name
  - done: `cargo build && ./target/debug/emaki -d ls; test $? -eq 2`
- [ ] 8. Cover it with the real binary (after: 7)
  - edit: `tests/session.rs` | read: `tests/session.rs:22-35,78-120,252-275,383-406`
  - contract: `two_clients_starting_at_once_share_one_session` now expects both to show the prompt and both to end with `[exited]`; new test: `attach_to("-d")` ends the first with `[detached]`
  - done: `cargo test --test session`

## Fresh session
- [ ] 9. Write `docs/decisions/0030-several-clients.md` from `git diff` + `PLAN.md`; update `docs/architecture.md:188-191,213-220,258`
  - done: records shipped behaviour and deviations; `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

Status: done 2026-12-24

# Server runtime

**Goal:** run the pure core and render code on real threads, with real shells, behind an in-memory client handle. No socket, protocol or raw mode, so `cargo run` still shows nothing.
**ADRs:** 0005 (threads, pacing), 0008 (frames), 0009 (core effects).

## Decisions
- Std threads and `std::sync::mpsc`; no new dependencies.
- The core thread keeps each `PaneInput`; the `PaneScreen` moves to render, keyed by `PaneId`. `Event` and `Effect` stay unchanged.
- Render owns the client's sender, so `Detached` and `Exited` always arrive after earlier frames.
- Pacing is a pure `Pacer` that is given `Instant`s, so its tests never sleep.
- Render keeps panes as `Box<dyn Screen>`, so painting is tested with fake screens.
- An off-screen dirty pane is only marked stale, and copied when it comes into view. With no client, nothing is copied.
- One client at a time: a new attach replaces the old client, which gets `Detached`. Messages carry a `ClientId`, so late ones from the old client are ignored.
- On attach the core applies `Event::Resize` first, then hands the client to render, which sends a full frame.
- `PaneExited` emits no `Effect::Close`, so the runtime itself drops both handles for that pane.
- End-to-end tests live in `src/server/runtime.rs`, not `tests/`: they need the crate-private `term::testing::Host`.

## Assumptions
- ⚠ Mirroring pane modes (application cursor, bracketed paste) to the host waits for the client plan. Titles and bells are dropped.
- ⚠ Spawning runs on the core thread, so opening a pane briefly delays input.
- Every pane uses the same `PaneOptions`, given to `start`.
- Dropping `Server` ends the session; dropping `Client` only detaches.

## Touches
- `src/server/render/{pacer,painter,worker}.rs`, `src/server/runtime.rs` (new)
- `src/server.rs`, `src/server/render.rs` (modify)
- `docs/decisions/0010-server-runtime.md` (new), `docs/architecture.md` (modify)

## Risks
- A client that never acks gets no more frames until it detaches or is replaced; there is no timeout yet.
- Tests with real shells depend on timing: poll with a deadline, as in `src/term/pane.rs:131`.

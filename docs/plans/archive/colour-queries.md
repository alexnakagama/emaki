Status: done 2026-12-26
# Colour query replies
**Goal:** Programs in panes that ask for the foreground, background, cursor or palette colours
(OSC 10/11/12/4 with `?`) get the colours of the host terminal.   **ADR:** 0032 (written last)
## Decisions
- The server asks each client's terminal once, in its first frame — colours are known before most programs ask, and work while detached.
- Replies are taken out of client input in the server, not in the client — clients keep only passing bytes, so `protocol::VERSION` stays 3.
- They are removed before `Core::input` — a reply must not activate a client, be held in `waiting`, or reach a pane.
- Only 10, 11, 12 and palette 0-15 are asked for; 16-255 are computed as the standard xterm cube and greys — 19 replies instead of 259.
- An unknown cursor colour is answered with the foreground.
- A query made before the colours are known waits up to 1 s in the pane, at most 64 of them — the first shell starts before the host replies; later than that, a reply would look like typing.
- The listener answers through a short `Mutex` that is never held while taking the terminal lock — the core still never locks a terminal.
- A split reply is held back only from its third byte (`ESC ]` + digit) — `Alt-]` alone must reach the pane at once.
## Assumptions
- ⚠ The last reply received wins for every pane, so with several clients the colours are those of the latest to attach, not of the active one.
- ⚠ A host theme change while attached is noticed only at the next attach.
- Colours a program sets with OSC 10/11/4 are not drawn today, so queries ignore them too.
- A host that never replies leaves queries unanswered, as now.
- Pixel-size queries (`TextAreaSizeRequest`) stay unsupported.
## Touches
- `src/term/colours.rs` (new), `src/term.rs`, `src/term/listener.rs`, `src/term/pane.rs` (modify)
- `src/server/host.rs` (new), `src/server.rs`, `src/server/render/viewer.rs`, `src/server/runtime.rs` (modify)
- `tests/session.rs`, `docs/architecture.md` (modify), `docs/decisions/0032-colour-queries.md` (new)
## Risks
- A reply split after `ESC` or `ESC ]` leaks to the pane as typing; hosts normally write each reply whole.
- A client that detaches before its terminal has replied leaves the replies to the user's shell.
- Programs that send a device attributes query after OSC 11 may see that reply first while the colours are still pending, and assume no support.

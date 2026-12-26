Status: done 2026-12-25

# Several clients on one session
**Goal:** attaching joins the clients already there, all showing the same view; the latest active one sets the size, and `emaki -d` detaches the others first.
**ADR:** new 0030 (task 9); amends [0010](../../decisions/0010-server-runtime.md) and [0011](../../decisions/0011-client-and-socket.md), where a new client replaces the old.
## Decisions
- One view for all: `State`, `Keys` and `Scene` stay single. Only the runtime and render know of several clients.
- The runtime keeps clients in order of activity, last = active. Input or attaching makes one active; a window resize does not, it only sets the size used once that client is active.
- Input is applied first and the session refitted after, so a click lands on what that client was shown.
- While a paste or a mouse report is incomplete, input from others is held until it ends or its sender leaves. Mixed in, the rest of the paste would run as typed keys.
- A client joining at such a moment does not become active, since `Event::Attach` ends the paste.
- When the active client leaves, the next most recent takes over through `Event::Attach`, which ends its paste and grab.
- Render composes one frame per tick, then fits and diffs it per client. Each has its own pacer and last frame, so a slow one delays no other.
- `fit` crops or pads from the top left. A smaller watcher may miss the bar and cursor until it types.
- Copied text goes to the active client only, so a watcher's clipboard is left alone. A bell goes to all.
- The prefix detach key detaches only the client that typed it.
- Takeover is a field of `Hello`, so `VERSION` becomes 3.
## Assumptions
- ⚠ The flag is `-d`, long form `--detach-others`, before the optional session name.
- A client taken over still prints `[detached]`; no reason is sent.
- Nothing shows how many clients are attached, and there is no read-only client or limit.
- Attaching from inside a session stays refused.
## Touches
- `src/server/render/viewer.rs` (new), `src/server/render/{painter,worker}.rs`, `src/server/render.rs` (modify)
- `src/server/{core,runtime,socket,daemon}.rs`, `src/server/core/keys.rs`, `src/{protocol,client,main}.rs` (modify)
- `tests/session.rs`, `docs/architecture.md`, `docs/decisions/0030-several-clients.md` (new)
## Risks
- Alternating between clients of different sizes resizes every pane each time: programs redraw, and hidden workspaces may be marked active (see ADR 0029).
- A client that stalls mid-paste holds the others' input until it disconnects; `emaki -d` is the way out.
- Servers running from before the upgrade refuse the new client. End those sessions with the old binary, or from inside.

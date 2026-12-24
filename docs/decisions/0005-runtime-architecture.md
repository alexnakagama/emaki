# 0005: Runtime architecture: core thread, render thread, one thread per pane

Status: Accepted
Date: 2026-12-24

## Context

ADRs 0001-0004 fix the client/server split, `alacritty_terminal`, a pure layout and
prefix keys. Still undecided is how the server runs: who owns state, where output is
parsed, and how frames reach clients. Every module except `layout` depends on this.

Constraints:

1. **Fast**: typing stays responsive while other panes flood output.
2. **Scalable**: hundreds of panes on one machine; cost per frame follows what is visible.
3. **Productive**: a small team can change behaviour and test it without real terminals.
4. Linux and macOS, mostly local use, a few clients at most.

Assumptions: "scalable" means panes and features, not many users per server. Remote use
is over SSH, so there is no network protocol of our own.

## Options considered

### A. Single-threaded event loop

One thread polls all PTYs and clients, parses, lays out and draws, as tmux does.
No locks and the simplest reasoning. But all parsing shares one core with input, so
floods need careful per-pane budgets, and we write the poll loop ourselves. tmux disables
kqueue and poll on macOS, calling them broken there, so that loop needs care ([source][tmux]).

### B. Threads with owned state

One core thread owns session state, one render thread draws, and each pane has a thread
that reads and parses its PTY. The pane thread already exists: `alacritty_terminal`'s
`EventLoop` handles non-blocking PTY I/O, parsing, input queues, synchronized-update
timeouts and child exit. Costs: a lock around each terminal, and over 1 MB per pane.

### C. Tokio tasks

One task per pane and client. Good for many sockets and timers, which emaki doesn't have.
Parsing is CPU-bound, so it needs budgets or its own threads anyway. We would replace the
crate's loop with our own, and async would spread through `server`.

## Measurements

Throwaway spike of B's pane threads: `alacritty_terminal` 0.26.0, 100x50 panes, Ryzen 5
4500 (6 cores), Linux, one short run. A and C were not benchmarked.

| Case                                             | Result                       |
|--------------------------------------------------|------------------------------|
| 200 idle panes                                   | 261 MB RSS, 201 threads      |
| Key to echoed snapshot, quiet                    | p50 0.14 ms, p99 0.43 ms     |
| Same, 8 other panes flooding                     | p50 0.43 ms, p99 3.6 ms      |
| Copying a flooding pane's screen, 1 flooding     | p50 0.9 ms, max 2.2 ms       |
| Same, 16 flooding                                | p50 2.4 ms, max 44 ms        |
| Output parsed, 1 / 4 / 8 panes                   | 66 / 191 / 234 MB/s in total |

Echo times exclude the client and the host terminal. Two conclusions: parsing gains from
several cores, and **waiting for a busy pane's lock can take tens of milliseconds**, so
the thread that handles keys must never take that lock.

## Comparison

Speed under load and productivity dominate.

| Criterion               | A. Event loop         | B. Threads            | C. Tokio             |
|-------------------------|-----------------------|-----------------------|----------------------|
| Typing during floods    | Needs manual budgets  | Isolated by design    | Needs manual budgets |
| Parsing across cores    | No                    | Yes                   | Yes                  |
| Memory per pane         | Lowest                | About 1.3 MB          | Low                  |
| Code we must write      | Most                  | Least                 | More                 |
| Reasoning and debugging | Simplest              | Simple if rules hold  | Hardest              |
| Backing out later       | Hard                  | Pane I/O is in `term` | Hard, async spreads  |

## Decision

Option B, with these rules.

```
client stdin -> [client reader] --keys--> [core] --input--> [pane thread] <-> PTY
                                            |                    |
                                       scene, pane ops      dirty flag, wakeup
                                            v                    v
host terminal <- client <- socket <------ [render] --brief lock--> pane terminal
```

- **Core thread** owns sessions, layout, bindings and focus. It takes events from one
  channel and applies `update(&mut State, Event) -> Vec<Effect>`. `update` does no I/O, so
  whole sessions can be tested by feeding events and checking effects.
- **The core never locks a terminal.** Work that needs the lock (copying, resizing,
  scrollback, selection) is sent to the render thread.
- **Pane threads** run the crate's `EventLoop`, so its `tty` module is also our PTY layer.
  Each pane has a dirty flag, so a flood queues at most one wakeup.
- **Render thread** receives a scene (visible panes and their rectangles), copies changed
  visible panes, composites, and diffs against the last frame sent to each client.
  Off-screen panes keep parsing but are never copied or drawn.
- **Frame pacing**: draw at once after idle, then at most every 8 ms. Each client has at
  most one unacknowledged frame; a slow client skips to the newest state.
- **Protocol**: length-prefixed messages over a Unix socket in a user-only directory, with
  a version check on connect. The server sends ready-to-write terminal bytes; the client
  sends input, size and terminal capabilities, and acknowledges frames.
- **One session, one shared size and viewport** at first.
- **Modules** stay as planned, in one crate. `term` also covers PTYs, and `server` contains
  `core` and `render`.

## Consequences

- Gains: responsive input under load, multi-core parsing, little I/O code of our own, and
  most behaviour testable without a PTY.
- Accepted costs:
  - Three kinds of thread; correctness depends on the no-lock rule for the core.
  - Several visible flooding panes can delay frames, though not key handling.
  - `term` is tied to more of `alacritty_terminal` than its parser.
  - A server crash ends its sessions, as in tmux.
- Known hazard: the crate's `Pty` calls `process::exit(1)` if a resize ioctl fails, which
  would kill every session. `EventLoop` accepts any `EventedPty`, so wrap `Pty` and handle
  the resize error ourselves.
- Revisit if: idle panes must cost well under 1 MB, 500 or more panes becomes normal, or
  key-to-screen latency exceeds 10 ms at p99 with 8 panes flooding.

## Follow-ups

- Repeat the spike on macOS; nothing here was measured there.
- Default scrollback size. Cells are 24 bytes, so 10,000 full lines of 100 columns take
  about 24 MB, far more than the pane's thread.
- Wire encoding for control messages.
- Clients of different sizes on one session.
- Next: plan `layout`, then a single-pane path from key to screen.

[tmux]: https://github.com/tmux/tmux/blob/master/osdep-darwin.c

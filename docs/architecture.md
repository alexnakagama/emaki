# Architecture

> Planned design. Only `layout`, `term` and `server` without its socket exist so far;
> create each other module when it has real code, and update this page as it lands.

## Layout model

- A session has workspaces, arranged vertically.
- A workspace is an unbounded horizontal strip of columns.
- A column holds one or more vertically stacked panes.
- The viewport is a window onto the strip and scrolls to keep the focused column visible.
- Column widths are presets (1/3, 1/2, 2/3, full) or a fixed number of cells.

## Processes

One binary, two roles, talking over a Unix domain socket:

- **Server**: owns PTYs, terminal state, layout and scrollback. Survives client exit.
- **Client**: puts the host terminal in raw mode, forwards input, writes the frames it receives.

## Server threads

No async runtime. [ADR 0005](decisions/0005-runtime-architecture.md) has the reasons and measurements.

```
client stdin -> [client reader] --keys--> [core] --input--> [pane thread] <-> PTY
                                            |                    |
                                       scene, pane ops      dirty flag, wakeup
                                            v                    v
host terminal <- client <- socket <------ [render] --brief lock--> pane terminal
```

- **Core** owns sessions, layout, bindings and focus. `update(&mut State, Event) -> Vec<Effect>` does no I/O.
- **Pane threads**, one per pane, run `alacritty_terminal`'s `EventLoop`: PTY I/O and parsing.
- **Render** copies changed visible panes, composites, and diffs against each client's last frame.

Rules:

- The core never locks a terminal. Copying, resizing, scrollback and selection go to the render thread.
- A flooding pane queues at most one wakeup.
- Off-screen panes keep parsing but are never copied or drawn.
- Draw at once after idle, then at most every 8 ms, with one unacknowledged frame per client.
- Wrap the crate's `Pty`: its own resize handler exits the process if the ioctl fails.

## Panes

`term::spawn` runs a program in a PTY and returns two handles
([ADR 0007](decisions/0007-term-handles.md)):

- `PaneInput`, for the core: queues input without locking. Dropping it closes the pane.
- `PaneScreen`, for render: copies the visible screen into a `Snapshot` and resizes it,
  through the `Screen` trait.

Pane events (`Dirty`, `Title`, `Bell`, `Exited`) go to a callback that must not block.
Not supported yet: scrolling, selection, mouse modes, clipboard, hyperlinks, underline
colour, palette changes and replies to colour or pixel-size queries.

## Core

`server::core` is pure ([ADR 0009](decisions/0009-core-behaviour.md)):

- Events are client input, a new view size and a pane's exit.
- Effects spawn, write to, resize and close panes, draw a `Scene`, detach and exit.

`server::runtime` runs the core thread, which receives the events and carries out the
effects ([ADR 0010](decisions/0010-server-runtime.md)). `start` returns a `Server`, and
`Server::attach` an in-memory `Client` that stands in for the socket. There is one client
at a time.

## Rendering

Composing and diffing in `server::render` are pure
([ADR 0008](decisions/0008-render-frames.md)):

- `Scene::from(&Workspace)` takes the view size, the placements in view and the separators.
- `compose` draws a scene and the panes' snapshots into a `Frame`.
- `diff` turns the previous and next frame into the bytes for the host terminal.

The render thread owns the panes' screens, copies the ones that are in view and changed,
and sends the client its frames. The next frame waits for the client's ack
([ADR 0010](decisions/0010-server-runtime.md)).

## Modules

| Module     | Responsibility                                                       |
|------------|----------------------------------------------------------------------|
| `layout`   | Pure data and operations: columns, focus, widths, viewport (exists)  |
| `term`     | A pane's terminal and PTY, backed by `alacritty_terminal` (exists)   |
| `server`   | `core` (state, input dispatch), `render` (compositing, diffing, pacing) and `runtime` (threads); sockets to come |
| `client`   | Raw mode, input forwarding, writing frames                           |
| `protocol` | Length-prefixed messages between client and server, version-checked  |

## Data flow

- Output: child process -> PTY -> pane thread -> terminal grid -> render thread -> terminal bytes -> client -> host terminal.
- Input: host terminal -> client -> core -> prefix binding, or the focused pane's thread -> PTY.

## Known hard parts

- Columns clipped at the viewport edge can cut a wide character in half; `compose` draws a space.
- Scrolling repaints most of the screen; use synchronized output to avoid tearing.
- Animation must be optional and able to drop frames.
- Images (kitty graphics protocol) are deferred.

## Milestones

1. One workspace: open, close, focus and resize columns; viewport follows focus, no animation.
2. Detach and reattach.
3. Stacked panes, then workspaces.
4. Animation and configuration.

## Open questions

- TODO(verify): thread and PTY behaviour on macOS; only Linux was measured.
- TODO(verify): default scrollback size.
- TODO(verify): encoding of `protocol` control messages.
- TODO(verify): behaviour when clients of different sizes attach to one session. Until then, they share one size and viewport.

# Architecture

> Design, partly built. One session of workspaces, each a strip of columns of stacked panes,
> runs and can be detached from and reattached to, pane history can be read and copied, a file
> configures it, and the strip slides when its view moves. Update this page as things land.

## Layout model

- A session has workspaces, arranged vertically. The last is always empty, and any other
  empty one is removed once you leave it.
- A workspace is an unbounded horizontal strip of columns.
- A column holds one or more vertically stacked panes.
- The viewport is a window onto the strip and scrolls to keep the focused column visible.
- Column widths are presets (1/3, 1/2, 2/3, full) or a fixed number of cells.

## Processes

One binary, two roles, talking over a Unix domain socket:

- **Server**: owns PTYs, terminal state, layout and scrollback. Survives client exit.
- **Client**: puts the host terminal in raw mode, forwards input, writes the frames it receives.

[ADR 0011](decisions/0011-client-and-socket.md) covers how the client finds or starts the
server, where the socket is and how they talk.

## Keys

By default, after the `Ctrl-b` prefix ([ADR 0004](decisions/0004-prefix-keybindings.md)): `c` opens a
column, `v` opens a pane below the focused one, `x` closes the focused pane, `h` and `l`
move the focus between columns, `k` and `j` (or up and down) move it within a stack, `r`
cycles the width presets, `-` and `=` shrink and grow the column, and `d` detaches. `K` and
`J` switch to the workspace above or below, `1` to `9` switch by position, and `{` and `}`
move the focused column up or down a workspace. `[` enters scroll mode, which reads the
focused pane's history, and `PageUp` enters it a page up. In the mode a cursor selects text
and `y` copies it to the host clipboard.
`/` searches the history upwards for literal text, and `n` and `N` go to the next match above
and below.
[ADR 0012](decisions/0012-stacked-panes.md) covers how stacks behave,
[ADR 0013](decisions/0013-workspaces.md) how workspaces do, and
[ADR 0014](decisions/0014-scrollback.md) scroll mode,
[ADR 0017](decisions/0017-select-and-copy.md) its cursor, selection and copying, and
[ADR 0023](decisions/0023-search.md) searching. The prefix and the keys
after it can be [configured](#configuration); the keys of scroll mode cannot.

`?` after the prefix lists the bound keys over the strip. The next key or mouse press closes
the list and is swallowed ([ADR 0020](decisions/0020-visible-ui.md)).

The host terminal marks pasted text, in which nothing is a key. It goes to the focused pane,
and in scroll mode it is dropped ([ADR 0018](decisions/0018-host-modes.md)).

## Mouse

A left click focuses a pane, dragging selects and copies, and the wheel reads history.
Programs that ask for the mouse get it, and on the alternate screen the wheel otherwise sends
arrow keys. After the wheel, the next key returns to live output and is handled as usual.
While the mouse is on, the host terminal's own selection needs Shift
([ADR 0019](decisions/0019-mouse.md)).

## Configuration

A server reads `$XDG_CONFIG_HOME/emaki/config.toml`, else `~/.config/emaki/config.toml`,
when it starts ([ADR 0015](decisions/0015-configuration.md)). A running session ignores
edits, and an error in the file stops a new one from starting. Every field is optional:

```toml
prefix = "ctrl-a"           # a ctrl- key; default "ctrl-b"
scrollback = 20000          # lines per pane, at most 1000000; default 10000
shell = ["bash", "-l"]      # program and arguments; default is your shell
column-width = "two-thirds" # one-third, half (default), two-thirds, full, or cells
resize-step = 10            # cells, 1 to 255; default 5
animation = 0               # slide time in ms, at most 1000; default 150, 0 is off
mouse = false               # default true
accent = "blue"             # marks the focus; default "green"
status-bar = false          # default true

[keys]                      # merged over the default keys
n = "open"
c = "none"                  # unbinds
H = "shrink"
L = "grow"
"|" = "cycle-width"
```

A key is a printable character, `space`, `enter`, `tab`, `up`, `down`, `left`, `right`,
`page-up`, `page-down`, `ctrl-a` to `ctrl-z` (`tab` and `enter` stand for `ctrl-i` and
`ctrl-m`) or `ctrl-space`.

`accent` is `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white` or the
`bright-` form of one.

The commands are `open`, `open-below`, `close`, `focus-left`, `focus-right`, `focus-up`,
`focus-down`, `workspace-up`, `workspace-down`, `workspace-1` to `workspace-9`,
`move-column-up`, `move-column-down`, `cycle-width`, `shrink`, `grow`, `detach`, `scroll`,
`scroll-page-up` and `help`.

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

- `PaneInput`, for the core: queues input and pastes without locking. A paste keeps its
  markers only for a program that asked for bracketed paste
  ([ADR 0018](decisions/0018-host-modes.md)). Dropping it closes the pane.
- `PaneScreen`, for render: copies the visible screen into a `Snapshot`, resizes it, scrolls
  it through the history and selects and copies text in it, through the `Screen` trait.

`PaneInput` also tells which directory the pane's program is in, asked of the system by
process id without locking. A new pane starts there when the pane was focused
([ADR 0022](decisions/0022-pane-directory.md)).

Pane events (`Dirty`, `Title`, `Bell`, `Copy`, `Mouse`, `Exited`) go to a callback that must
not block. `Mouse` carries what the program wants of the mouse, when that changes.
Not supported yet: reading the clipboard, hyperlinks, underline
colour, palette changes and replies to colour or pixel-size queries.

## Core

`server::core` is pure ([ADR 0009](decisions/0009-core-behaviour.md)):

- Events are client input, a client attaching, a new view size, a pane's exit, a change
  of its mouse modes and of its title. Mouse reports arrive in the input.
- Effects spawn, write to, paste into, resize, scroll and close panes, draw a `Scene`, detach and exit.
- The state holds a `layout::Workspaces`. Only the active workspace is drawn, and the
  session exits when none has a pane.
- With a status bar, panes are laid out in one row less than the view. The scene carries
  what the bar, the help and an empty workspace say: the columns' names, from titles stripped
  of control characters, and hints made from the bound keys
  ([ADR 0020](decisions/0020-visible-ui.md), [ADR 0021](decisions/0021-readable-ui.md)).

`server::runtime` runs the core thread, which receives the events and carries out the
effects ([ADR 0010](decisions/0010-server-runtime.md)). `start` returns a `Server`, and
`Server::attach` an in-memory `Client`, which `server::socket` connects to a client
process. There is one client at a time. `server::daemon` is the server process.

## Rendering

Composing and diffing in `server::render` are pure
([ADR 0008](decisions/0008-render-frames.md)):

- `Scene::from(&Workspace)` takes the view size, the workspace's id, and the placements,
  separators and dividers of the whole strip. `Scene::shifted` moves it sideways and keeps
  what is in view.
- `compose` draws a scene and the panes' snapshots into a `Frame`, with the position of a
  scrolled pane. It dims the panes without the focus, then draws the hint of an empty
  workspace and the help over the strip, and the status bar in a row below it
  ([ADR 0020](decisions/0020-visible-ui.md)). The bar names the columns, and after the prefix
  holds key hints instead ([ADR 0021](decisions/0021-readable-ui.md)).
- `diff` turns the previous and next frame into the bytes for the host terminal. A frame
  also carries the focused pane's cursor-key and keypad modes, which the host takes on
  ([ADR 0018](decisions/0018-host-modes.md)), and whether the host should report the mouse
  ([ADR 0019](decisions/0019-mouse.md)).

The render thread owns the panes' screens, copies the ones that are in view and changed,
and sends the client its frames. Copied text goes out with the next one, as OSC 52
([ADR 0017](decisions/0017-select-and-copy.md)). The next frame waits for the client's ack
([ADR 0010](decisions/0010-server-runtime.md)).

When the view moves along the strip, the render thread slides it there
([ADR 0016](decisions/0016-animation.md)). The core is already in the final state, and the
position depends only on the time, so a slow client skips steps.

## Modules

| Module     | Responsibility                                                       |
|------------|----------------------------------------------------------------------|
| `layout`   | Pure data and operations: workspaces, columns, stacks, focus, widths, viewport (exists) |
| `term`     | A pane's terminal and PTY, backed by `alacritty_terminal` (exists)   |
| `server`   | `core` (state, input dispatch), `render` (compositing, diffing, pacing), `runtime` (threads), `socket` (connections) and `daemon` (the process) (exists) |
| `client`   | Raw mode, input forwarding, writing frames, starting the server (exists) |
| `config`   | Reading and checking `config.toml` (exists)                          |
| `protocol` | Length-prefixed, version-checked messages and the socket directory (exists) |

## Data flow

- Output: child process -> PTY -> pane thread -> terminal grid -> render thread -> terminal bytes -> client -> host terminal.
- Input: host terminal -> client -> core -> prefix binding, or the focused pane's thread -> PTY.

## Known hard parts

- Columns clipped at the viewport edge can cut a wide character in half; `compose` draws a space.
- Scrolling repaints most of the screen; use synchronized output to avoid tearing.
- A slide repaints most of the screen in every frame, up to megabytes of colourful text.
  It can be turned off, and drops frames for a slow client.
- Images (kitty graphics protocol) are deferred.

## Milestones

1. One workspace: open, close, focus and resize columns; viewport follows focus, no animation. (done)
2. Detach and reattach. (done)
3. Stacked panes, then workspaces. (done)
4. Animation and configuration. (done)

## Open questions

- TODO(verify): thread and PTY behaviour on macOS; only Linux was measured.
- TODO(verify): whether 10,000 lines is the right default scrollback; its memory use was not
  measured.
- TODO(verify): whether several clients may attach to one session. For now a new one replaces the old.

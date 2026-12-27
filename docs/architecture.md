# Architecture

> Design, partly built. Named sessions of workspaces, each a split tree of panes, run and can
> be detached from and reattached to, pane history can be read and copied, and a file
> configures it. Update this page as things land.

## Layout model

- A session has workspaces, arranged vertically. The last is always empty, and any other
  empty one is removed once you leave it.
- A workspace is a binary split tree. Each split puts two parts side by side or one above
  the other, with a line between them.
- Every pane of the workspace on screen is visible, unless one is zoomed to fill it. Only a
  terminal too small for the tree clips it.
- Zoom leaves the tree as it is. Moving the focus, opening or swapping a pane or changing a
  size ends it ([ADR 0028](decisions/0028-pane-zoom.md)).
- A new pane takes half of the focused one, along its longer side unless told which.
- A split keeps its sides' shares when the terminal resizes.
- Opening a pane resizes only the pane it splits, closing one only the other side of its
  split, and focusing none, except that ending a zoom resizes the pane that was zoomed.
  Swapping two panes resizes at most those two, and equalizing may resize any
  ([ADR 0042](decisions/0042-last-swap-equalize.md)).

[ADR 0024](decisions/0024-split-tree.md) has the reasons and the details.

## Processes

One binary, two roles, talking over a Unix domain socket:

- **Server**: owns PTYs, terminal state, layout and scrollback. Survives client exit.
- **Client**: puts the host terminal in raw mode, forwards input, writes the frames it receives.

[ADR 0011](decisions/0011-client-and-socket.md) covers how the client finds or starts the
server, where the socket is and how they talk.

Each session has a server process and a directory of its own.
[ADR 0026](decisions/0026-named-sessions.md) covers naming, listing and ending them.

`emaki run <session> <command> [-- <program> [<arg>...]]` runs a command in a running session
without attaching to it. The command acts on the focused pane, as its key would, and one that
opens a pane can be given a program to run there. Commands that need someone at the keys, and
`reload`, are refused ([ADR 0044](decisions/0044-cli-control.md)). A pane closes when its
program ends, unless `--keep` asked for it to stay
([ADR 0046](decisions/0046-keep-panes.md)).

## Keys

By default, after the `Ctrl-b` prefix ([ADR 0004](decisions/0004-prefix-keybindings.md)): `c` opens a
pane, `s` and `v` open one right of or below the focused one, `x` closes the focused pane,
`z` zooms it or brings the splits back, `a` runs a
[finished program](#configuration) again,
`h`, `j`, `k` and `l` (or the arrows) move the focus and `;` returns it to the last pane,
`-` and `=` change its width, `_` and `+` its height, `<` and `>` swap it with the previous
or next pane, `e` gives the panes even shares, `d` detaches and `r`
[reloads the settings](#configuration). `K` and `J` switch to the
workspace above or below, `1` to `9` switch by position, `Tab` returns to the last
workspace, and `{` and `}` move the focused pane up or down a workspace.
`[` enters scroll mode, which reads the focused
pane's history, and `PageUp` enters it a page up. In the mode a cursor selects text
and `y` copies it to the host clipboard.
`/` searches the history upwards for literal text, and `n` and `N` go to the next match above
and below.
[ADR 0024](decisions/0024-split-tree.md) covers how panes behave,
[ADR 0013](decisions/0013-workspaces.md) how workspaces do,
[ADR 0042](decisions/0042-last-swap-equalize.md) going back, swapping and equalizing,
[ADR 0014](decisions/0014-scrollback.md) scroll mode,
[ADR 0017](decisions/0017-select-and-copy.md) its cursor, selection and copying, and
[ADR 0023](decisions/0023-search.md) searching. `,` after the prefix names the focused pane and
`.` the active workspace, typed at a prompt over the bar; a blank name clears it
([ADR 0041](decisions/0041-names.md)). The prefix and the keys
after it can be [configured](#configuration); the keys of scroll mode cannot.

`?` after the prefix lists the bound keys over the panes. The next key or mouse press closes
the list and is swallowed ([ADR 0020](decisions/0020-visible-ui.md)).

The host terminal marks pasted text, in which nothing is a key. It goes to the focused pane,
and in scroll mode it is dropped ([ADR 0018](decisions/0018-host-modes.md)).

## Mouse

A left click focuses a pane, dragging selects and copies, and the wheel reads history. A left
click on a workspace or pane in the status bar goes to it
([ADR 0039](decisions/0039-clickable-bar.md)). Dragging the line between two panes moves it,
and resizes them as it goes ([ADR 0040](decisions/0040-drag-resize.md)).
Programs that ask for the mouse get it, and on the alternate screen the wheel otherwise sends
arrow keys. After the wheel, the next key returns to live output and is handled as usual.
While the mouse is on, the host terminal's own selection needs Shift
([ADR 0019](decisions/0019-mouse.md)). So does its click on a link, which programs set with
OSC 8 and the host underlines and opens ([ADR 0033](decisions/0033-hyperlinks.md)). Some
terminals use another modifier.

## Configuration

A server reads `$XDG_CONFIG_HOME/emaki/config.toml`, else `~/.config/emaki/config.toml`,
when it starts ([ADR 0015](decisions/0015-configuration.md)), and an error in the file stops
a new one from starting. `r` after the prefix reads it again in the running session
([ADR 0043](decisions/0043-config-reload.md)). All of it applies at once, but `shell` and
`scrollback` only to new panes. A file with an error changes nothing, and the error is shown
until the next input. Every field is optional:

```toml
prefix = "ctrl-a"           # a ctrl- key; default "ctrl-b"
scrollback = 20000          # lines per pane, at most 1000000; default 10000
shell = ["bash", "-l"]      # program and arguments; default is your shell
resize-step = 10            # cells, 1 to 255; default 5
mouse = false               # default true
status-bar = false          # default true
animation = 150             # ms a workspace switch slides, 0 to 1000; 0 jumps
bell = false                # ring your terminal when a pane does; default true
activity = false            # mark output out of sight; default true

[keys]                      # merged over the default keys
n = "open"
c = "none"                  # unbinds
H = "shrink"
L = "grow"
"|" = "open-right"
g = { open = ["lazygit"] }  # opens a pane running a program
t = { open = ["cargo", "test"], keep = true }  # and stays when it ends

[theme]                     # colours; the values shown are the defaults
accent = "green"            # marks the focus
on-accent = "black"         # text on the accent
separator = "bright-black"  # lines between panes, and the bar's divider
muted = "bright-black"      # inactive names in the bar
bar-text = "default"
alert = "yellow"            # a pane that rang the bell, in the bar
bar-background = "default"
match-text = "black"        # a search match
match-background = "yellow"
# selection = "blue"        # behind the selection; unset, it is in inverse
```

A key is a printable character, `space`, `enter`, `tab`, `up`, `down`, `left`, `right`,
`page-up`, `page-down`, `ctrl-a` to `ctrl-z` (`tab` and `enter` stand for `ctrl-i` and
`ctrl-m`) or `ctrl-space`.

A colour is `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, the
`bright-` form of one, `default` for the terminal's own, or `#rrggbb`. A top-level `accent`
is the older form of `theme.accent`, and setting both is an error
([ADR 0025](decisions/0025-theme.md)).

The commands are `open`, `open-right`, `open-below`, `close`, `rerun`, `zoom`, `focus-left`, `focus-right`,
`focus-up`, `focus-down`, `last-pane`, `swap-previous`, `swap-next`, `equalize`,
`workspace-up`, `workspace-down`, `last-workspace`, `workspace-1` to `workspace-9`,
`move-pane-up`, `move-pane-down`, `shrink`, `grow`, `shrink-height`, `grow-height`,
`detach`, `reload`, `scroll`, `scroll-page-up`, `help`, `rename-pane` and `rename-workspace`.

A key can open a pane running a program instead: a table with one of `open`, `open-right` or
`open-below`, and the program and its arguments. It starts in the focused pane's directory,
and is looked for only when the key is pressed. If it cannot be started, a notice says why
until the next input, as for the shell ([ADR 0045](decisions/0045-program-keys.md)).

The pane closes when the program ends. With `keep = true` in the table it stays instead,
showing its last output and exit status, until Enter or `x` after the prefix closes it
([ADR 0046](decisions/0046-keep-panes.md)). Until then `a` after the prefix, or `rerun` from
[outside](#processes), runs the program again in the same pane, on a new screen
([ADR 0047](decisions/0047-rerun-pane.md)).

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
  ([ADR 0018](decisions/0018-host-modes.md)). It reports the focus to a program that asked,
  after a marked paste if one is under way ([ADR 0036](decisions/0036-focus-events.md)).
  Dropping it closes the pane.
- `PaneScreen`, for render: copies the visible screen into a `Snapshot`, resizes it, scrolls
  it through the history and selects and copies text in it, through the `Screen` trait.

`PaneInput` also tells which directory the pane's program is in, asked of the system by
process id without locking. A new pane starts there when the pane was focused
([ADR 0022](decisions/0022-pane-directory.md)).

When a kept program ends, the runtime drops its `PaneInput` and leaves the `PaneScreen`, so
the output can still be read ([ADR 0046](decisions/0046-keep-panes.md)). It also remembers how
each kept pane was started, and a rerun replaces both handles under the same pane id
([ADR 0047](decisions/0047-rerun-pane.md)).

Pane events (`Dirty`, `Title`, `Bell`, `Activity`, `Copy`, `Mouse`, `Exited`) go to a callback
that must not block. `Mouse` carries what the program wants of the mouse, when that changes.
`Bell` is sent once until `PaneInput` is told it was heard, and `Activity` once for each time
`PaneInput` asks to watch for output; neither call locks
([ADR 0029](decisions/0029-bell-and-activity.md)).
`PaneInput` is also told the host terminal's colours, with which the pane answers its program's
colour queries, holding those asked too early for up to a second
([ADR 0032](decisions/0032-colour-queries.md)).
A pane answers for the kitty keyboard protocol, and its snapshot carries the flags its program
asked for ([ADR 0035](decisions/0035-kitty-keyboard.md)).
`PaneInput` is told the size of a cell too, which with the pane's size gives the PTY's window
size in pixels and the answer to `CSI 14 t`
([ADR 0037](decisions/0037-pixel-size.md)).

A pane takes the kitty graphics commands out of its program's output before the backend reads
it, and keeps the images, at most 64 MiB of them
([ADR 0038](decisions/0038-images.md)). Its snapshot names the part of an image that each
Unicode placeholder shows. `PaneInput` is told whether images work, without which the commands
get no reply.

Not supported yet: reading the clipboard, palette
changes, replies to `CSI 16 t`, which asks for the size of a cell, and images other than
those sent directly and shown by placeholders.

## Core

`server::core` is pure ([ADR 0009](decisions/0009-core-behaviour.md)):

- Events are client input, a client attaching, a new view size, a pane's exit, the end of a
  kept pane's program, a change
  of its mouse modes and of its title, its bell and its output while watched, and whether any
  client's terminal has the focus, the settings or their error after a reload, why a pane
  could not be started or run again, and a command from outside the session. Mouse reports arrive in the
  input.
- Effects spawn, write to, paste into, resize, scroll, watch and close panes, tell a pane it
  gained or lost the focus, run a finished pane's program again, ring the bell, draw a `Scene`, detach, reload and exit.
- A spawn names the program of a program key, or none for the shell
  ([ADR 0045](decisions/0045-program-keys.md)), and whether to keep the pane.
- A kept pane whose program ended stays in the layout. While it has the focus, Enter closes
  it and other input is dropped ([ADR 0046](decisions/0046-keep-panes.md)).
- A pane has the focus if it is the active workspace's focused one and a client's terminal
  has it. The state compares this after every action, so a pane is told before what is typed
  next ([ADR 0036](decisions/0036-focus-events.md)).
- The state keeps a mark for each pane that rang or printed out of sight, clears it once the
  pane is seen, and watches panes as they leave the screen. The bar's data carries the marks
  ([ADR 0029](decisions/0029-bell-and-activity.md)).
- Keys emaki reads may arrive in the kitty keyboard protocol and are read as their legacy
  bytes. The scene says when emaki is reading them
  ([ADR 0035](decisions/0035-kitty-keyboard.md)).
- The state holds a `layout::Workspaces`. Only the active workspace is drawn, and the
  session exits when none has a pane.
- With a status bar, panes are laid out in one row less than the view. The scene carries
  what the bar, the help and an empty workspace say: the panes' names, from titles stripped
  of control characters, and hints made from the bound keys
  ([ADR 0020](decisions/0020-visible-ui.md), [ADR 0021](decisions/0021-readable-ui.md)).

`server::runtime` runs the core thread, which receives the events and carries out the
effects ([ADR 0010](decisions/0010-server-runtime.md)). `start` returns a `Server`, and
`Server::attach` an in-memory `Client`, which `server::socket` connects to a client
process. `server::daemon` is the server process.

A connection may ask for a command in place of attaching. `Server::run` hands it to the core
thread and waits for what came of it, which the socket thread sends back
([ADR 0044](decisions/0044-cli-control.md)).

The runtime takes a host terminal's replies about its colours out of the client's input, with
`server::host`, before the core sees it, and tells the panes
([ADR 0032](decisions/0032-colour-queries.md)). It takes out the focus reports the same way,
and tells the core when whether any client has the focus changes. A client has it from
attaching until its terminal says otherwise ([ADR 0036](decisions/0036-focus-events.md)).

It takes out what a terminal says of showing images too, tells the render thread which clients
can, and tells the panes whether the active client's can
([ADR 0038](decisions/0038-images.md)).

A client says how large a cell of its terminal is, and the runtime tells the panes the active
client's ([ADR 0037](decisions/0037-pixel-size.md)).

Several clients may be attached, all showing the same view
([ADR 0030](decisions/0030-several-clients.md)). The one that typed or attached last is the
active one, and the view has its terminal's size. While its paste or mouse report is
incomplete, the runtime holds back what the others type.

## Rendering

Composing and diffing in `server::render` are pure
([ADR 0008](decisions/0008-render-frames.md)):

- `Scene::from(&Workspace)` takes the view size, the workspace's id, and the placements of
  the panes and the lines between them.
- `compose` draws a scene and the panes' snapshots into a `Frame`, with the position of a
  scrolled pane. It dims the panes without the focus, then draws the hint of an empty
  workspace and the help over the panes, and the status bar in a row below it
  ([ADR 0020](decisions/0020-visible-ui.md)). The bar names the panes and the named workspaces
  ([ADR 0041](decisions/0041-names.md)), and after the prefix holds key hints instead
  ([ADR 0021](decisions/0021-readable-ui.md)). A notice covers the last rows, and the search or rename prompt covers the bar. It marks the panes and
  workspaces that rang or printed out of sight
  ([ADR 0029](decisions/0029-bell-and-activity.md)). It joins the lines
  where they meet, fills the bar's active items and colours all of this from the theme
  ([ADR 0025](decisions/0025-theme.md)).
- `diff` turns the previous and next frame into the bytes for the host terminal. A frame
  also carries the focused pane's cursor-key and keypad modes, which the host takes on
  ([ADR 0018](decisions/0018-host-modes.md)), the cursor's shape and blinking that its
  program asked for ([ADR 0031](decisions/0031-cursor-shape.md)), and whether the host should
  report the mouse ([ADR 0019](decisions/0019-mouse.md)). It carries the pane's kitty keyboard
  flags too, or none while emaki reads the keys
  ([ADR 0035](decisions/0035-kitty-keyboard.md)). Cells keep their links, which it sends as
  OSC 8 and closes before the update ends
  ([ADR 0033](decisions/0033-hyperlinks.md)). An underline's colour is part of the style, sent
  in the colon form of SGR 58 ([ADR 0034](decisions/0034-underline-colour.md)). A cell of an
  image is sent as a placeholder whose colours name the image and placement
  ([ADR 0038](decisions/0038-images.md)).

The render thread owns the panes' screens, copies the ones that are in view and changed,
and composes one frame, which it crops or pads to each client's terminal and diffs against
what that client shows ([ADR 0030](decisions/0030-several-clients.md)). When the workspace changes, it slides the pane area up or
down, leaving the bar, help and prompt still
([ADR 0027](decisions/0027-workspace-slide.md)). Copied text goes out with the active
client's next frame, as OSC 52 ([ADR 0017](decisions/0017-select-and-copy.md)), and a bell
with every client's ([ADR 0029](decisions/0029-bell-and-activity.md)). A client's next frame
waits for its own ack ([ADR 0010](decisions/0010-server-runtime.md)). A client's first frame
also asks its terminal for its colours ([ADR 0032](decisions/0032-colour-queries.md)). Each full
frame turns on the host's focus reports, whatever the panes asked for
([ADR 0036](decisions/0036-focus-events.md)).

Each client's terminal holds its own images. Ahead of a frame's cells, `render` sends the ones
it lacks, at most 1 MiB at a time, and blanks their cells until they are there. It deletes
those that no pane has any more, and all of them before letting the client go
([ADR 0038](decisions/0038-images.md)).

## Modules

| Module     | Responsibility                                                       |
|------------|----------------------------------------------------------------------|
| `layout`   | Pure data and operations: workspaces, split trees, focus, sizes (exists)                 |
| `term`     | A pane's terminal and PTY, backed by `alacritty_terminal` (exists)   |
| `server`   | `core` (state, input dispatch), `host` (the host terminal's colours, image support and focus reports), `render` (compositing, diffing, pacing), `runtime` (threads), `socket` (connections) and `daemon` (the process) (exists) |
| `client`   | Raw mode, input forwarding, writing frames, starting the server (exists) |
| `config`   | Reading and checking `config.toml` (exists)                          |
| `protocol` | Length-prefixed, version-checked messages and the socket directory (exists) |

## Data flow

- Output: child process -> PTY -> pane thread (takes out graphics commands) -> terminal grid -> render thread -> terminal bytes -> client -> host terminal.
- Input: host terminal -> client -> runtime (takes out colour and graphics replies and focus reports) -> core -> prefix binding, or the focused pane's thread -> PTY.

## Known hard parts

- Panes clipped by a terminal too small for them can cut a wide character in half; `compose`
  draws a space.
- Scrolling repaints most of the screen; use synchronized output to avoid tearing.
- Images are shown only on host terminals with Unicode placeholders, and programs that use
  classic placements show nothing ([ADR 0038](decisions/0038-images.md)).

## Milestones

1. One workspace: open, close, focus and resize panes. (done)
2. Detach and reattach. (done)
3. Stacked panes, then workspaces. (done)
4. Configuration. (done)
5. Split tree layout. (done)

## Open questions

- TODO(verify): thread and PTY behaviour on macOS; only Linux was measured.
- TODO(verify): whether 10,000 lines is the right default scrollback; its memory use was not
  measured.

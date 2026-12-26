# 0031: Cursor shape passthrough

Status: accepted (2026-12-25); settles the cursor shape deferred in
[0008](0008-render-frames.md) and left out of [0018](0018-host-modes.md)

**Context.** A program's cursor shape (DECSCUSR) stopped at the pane, so an editor that shows
its mode with a bar or a block looked the same in every mode.

**Decision.** The host terminal shows the shape and blinking the focused pane's program asked
for, and its own default when none was asked for.

- It is a host mode like the cursor keys: a field of `Snapshot` and `Frame`, diffed per client.
  A client's first frame always sends it. It is not part of `Cursor`, which is absent while
  the cursor is hidden.
- The style is an `Option`, and `None` is sent as `CSI 0 q`. An unset pane must not force a
  block on a host that defaults to a bar.
- The backend reports an unset style as its configured default, so that default is
  `HollowBlock`, which no escape sequence can ask for, and is read back as `None`. Testing for
  `Block` would lose an explicit `CSI 2 q`.
- Scroll mode, and so the search prompt over it, uses the host's default: its cursor is
  emaki's, not the program's.
- A workspace slide takes the style of the arriving side.
- There is no config option and no protocol change; clients only pass the bytes on.

**Deviations from the plan.** None.

**Consequences.**

- `CSI ? 12 h` without a shape stays `None`, so its blinking is dropped.
- Some terminals read `CSI 0 q` as a blinking block, not the user's configured default. There,
  attaching alone changes the cursor.
- Leaving resets the style to the default, not to what the host had before.

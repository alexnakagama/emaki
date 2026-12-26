# 0032: Colour query replies

Status: accepted (2026-12-26); amends "input bytes reach panes unchanged" in
[0009](0009-core-behaviour.md)

**Context.** A program in a pane that asked for the terminal's colours (OSC 10, 11, 12 or 4
with `?`) got no reply, so it could not tell a light background from a dark one.

**Decision.** The server learns the host terminal's colours and each pane's listener answers
with them.

- The server asks every client's terminal once, in its first frame. The colours are then
  known before most programs ask, and are still there while detached. 10, 11, 12 and palette
  0-15 are asked for; 16-255 are computed as xterm's cube and greys, which makes 19 replies
  instead of 259. An unknown cursor colour is the foreground.
- Replies are taken out of client input in the server (`server::host`), so clients still only
  pass bytes and `protocol::VERSION` is unchanged. This happens before the core sees the
  input: a reply does not activate its client, is not held back behind another client's
  input, and reaches no pane. This is the exception to 0009.
- A reply cut between reads is held from `ESC ]` and a digit, up to 64 bytes. Nothing is
  held before that, since `Alt-]` alone must reach the pane at once. Once a client's 19
  colours are answered, its input is no longer searched.
- A query for a colour not yet known waits in the pane for up to a second, at most 64 of
  them, because the first shell starts before the host replies. A later answer would reach
  the program as typing.
- The listener and `PaneInput::set_colours` share the colours through a `Mutex` that is never
  held while taking the terminal lock, so the core still never locks a terminal.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- The last reply received wins for every pane: with several clients the colours are those of
  the latest to attach, not of the active one.
- A change of the host's theme is noticed only at the next attach.
- A host that does not reply leaves queries unanswered, except those for 16-255.
- Colours a program sets with OSC 10, 11 or 4 are not drawn, and queries ignore them too.
  Pixel-size queries are still unanswered.
- A reply cut right after `ESC` or `ESC ]` reaches the pane as typing. A client that
  detaches before its terminal has replied leaves the replies to the user's shell.
- A waiting cursor query is answered with the foreground if that arrives in an earlier read
  than the cursor's own reply.
- A program that sends a device attributes query after OSC 11 may see that answer first
  while the colours are still unknown, and take colour queries for unsupported.

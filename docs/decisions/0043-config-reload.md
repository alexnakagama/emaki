# 0043: Config reload

Status: accepted (2026-12-26); extends [0015](0015-configuration.md), which had no reload

**Context.** An edit to `config.toml` took effect only with a new server, which meant ending
the session.

**Decision.**

- `reload`, on `r` after the prefix, reads the file again. It can be rebound and does not
  repeat. There is no file watcher.
- The file is read on a short-lived `reload` thread that answers with a message to the core,
  which never waits for a disk.
- `main` hands the server a loader, `runtime::Load`, and uses the same one to start.
  `config` depends on `core`, so `server` cannot import it.
- All or nothing: the whole file is checked as at start, so a failed load changes no
  setting. A missing file means the defaults.
- Applied at once: the prefix and keys, the resize step, mouse, theme and highlights (in
  open panes too), status bar, animation, bell and activity. Only new panes get the new
  `shell` and `scrollback`.
- The session's name, `EMAKI` and the rest of the panes' environment stay as the server
  started with them.
- The result, `Settings reloaded` or the error, is a notice over the last rows, wrapped, as
  TOML errors span several lines. It has no timer: the next input other than bare mouse
  motion clears it and still acts. This includes input that asks for nothing yet, such as
  the prefix alone. Control characters are drawn as spaces, as the error quotes the file.
- A new status bar setting resizes the panes, as a client's resize does.
- Turning the mouse off drops a held button, which would report no release. Turning
  activity off removes its marks.
- The help stays at 20 lines: `reload` shares the line of `detach`. The hints after the
  prefix do not list it.

**Deviations from the plan.** None in behaviour.

**Consequences.**

- The file's path and the `PATH` that `shell` is looked for in are those of the client that
  started the server, not of the one that reloads.
- Only the session the key is typed in reloads, and there is no `emaki reload` command.
- A program that asks for kitty key releases may get the release of `r`, which would clear
  the notice early. This has not been checked by hand.

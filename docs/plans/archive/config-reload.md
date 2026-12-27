Status: done 2026-12-26
# Config reload
**Goal:** A prefix key re-reads `config.toml` in the running server and applies it. A bad file changes nothing and its error is shown.
**ADR:** extends [0015](../../decisions/0015-configuration.md) ("there is no reload"); new one is 0043.
## Decisions
- `reload`, on `r` after the prefix, not repeating — explicit, like tmux's usual binding; no file watcher.
- The file is read on a short-lived `reload` thread that answers with a `CoreMsg` — the core thread never waits for a disk.
- The server gets a loader, `fn() -> io::Result<(PaneOptions, Settings)>`, from `main` — `config` depends on `core`, so `server` must not import `config`.
- All or nothing: `config::load` already checks the whole file, so a failed load touches no state.
- Applied at once: keys, resize step, mouse, theme, highlights (also in open panes), status bar, animation, bell, activity. New panes only: `shell`, `scrollback`.
- Kept from the start of the server: session name, `EMAKI` and the panes' other environment.
- The result is a new `Scene::notice`, drawn over the bottom rows and wrapped, since TOML errors have several lines. No timer: the next input other than bare mouse motion clears it and still acts.
- Turning the status bar on or off resizes panes through `set_view`, as a client's resize does.
## Assumptions
- A missing file means the defaults, as at start.
- ⚠ The path and `PATH` are those of the client that started the server, not of the one that reloads.
- ⚠ Only the current session reloads; there is no `emaki reload` command.
- Help stays at 20 lines: reload shares the `detach` line. The hints after the prefix do not list it.
## Touches
- `src/server/core.rs`, `src/server/core/{bindings,keys}.rs` (modify)
- `src/server/render.rs`, `src/server/render/{compose,painter,worker}.rs` (modify), `src/server/render/notice.rs` (new)
- `src/term.rs`, `src/term/screen.rs`, `src/server/{runtime,daemon,socket}.rs`, `src/main.rs`, `tests/session.rs` (modify)
- `docs/architecture.md`, `docs/decisions/0015-configuration.md` (modify), `docs/decisions/0043-config-reload.md` (new)
## Risks
- A focused program using kitty key-release reports may get the release of `r` after the reload, which would clear the notice early. Check by hand.
- A button held while `mouse` is turned off never reports its release, so the grab must be dropped.
- The error quotes the file, so control characters (tabs too) must be replaced before drawing.

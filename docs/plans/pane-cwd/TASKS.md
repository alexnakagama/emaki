# Tasks: pane-cwd
Status: not started

- [ ] 1. Look up a process's directory on Linux
  - edit: `src/term/cwd.rs` (new), `src/term.rs` | read: `src/term.rs:1-20`
  - contract: `pub(super) fn of(pid: u32) -> Option<PathBuf>` — foreground group's cwd, else `pid`'s own
  - contract: `tpgid` is the 6th field after the last `)` in `/proc/<pid>/stat`; `<= 0` means none
  - contract: private `foreground(pid: u32) -> Option<u32>` and `cwd(pid: u32) -> Option<PathBuf>` hold the `cfg(target_os)` code
  - test: a child started in a known directory; a program name containing `) `; an unused pid gives `None`
  - done: `cargo test term::cwd`
- [ ] 2. Expose it on the pane's input handle
  - edit: `src/term/pane.rs` | read: `src/term/pane.rs:16-23`, `src/term/pane.rs:95-141`, `src/term/pane.rs:155-205`
  - contract: `PaneInput` gains `pid: u32`, from `pty.child().id()` before `PanePty::new` takes `pty`
  - contract: `pub fn cwd(&self) -> Option<PathBuf>` — never locks the terminal
  - test: `set -m; cd /; (cd /usr && echo ready && exec sleep 60)` gives `/usr`; a plain `cd /usr` in the shell does too
  - done: `cargo test term::pane`
- [ ] 3. Add the macOS lookup (after: 1)
  - edit: `src/term/cwd.rs`, `Cargo.toml` | read: `Cargo.toml:22-33`, `src/term/pty.rs:47-55` (SAFETY comment style)
  - contract: `[target.'cfg(target_os = "macos")'.dependencies] libc = "0.2"`
  - contract: `proc_pidinfo` with `PROC_PIDTBSDINFO` (`e_tpgid`) and `PROC_PIDVNODEPATHINFO` (`pvi_cdir.vip_path`, a `[[c_char; 32]; 32]`); a short return is `None`
  - done: `rustup target add aarch64-apple-darwin && cargo check --all-targets --target aarch64-apple-darwin`

--- session cut: term -> server ---

- [ ] 4. Start new panes in the source pane's directory (after: 2)
  - edit: `src/server/core.rs`, `src/server/runtime.rs`, `tests/session.rs` | read: `src/server/core.rs:68-75`, `src/server/core.rs:186-210`, `src/server/runtime.rs:226-280`, `tests/session.rs:1-140`, `tests/session.rs:228-250`
  - contract: `Effect::Spawn { pane: PaneId, size: Size, from: Option<PaneId> }` — `from` is `workspaces.active().focused()`, read before the layout changes
  - contract: `fn spawn(&mut self, pane: PaneId, size: Size, from: Option<PaneId>) -> Result<(), Stop>` sets the cloned options' `cwd` only if the lookup succeeds
  - update: spawn assertions at `src/server/core.rs` 693, 864, 892, 1011, 1435, 1547, 1567
  - test (core): `from` is the old focus for both commands, and `None` for the first pane and in an empty workspace
  - test (session): `mkdir ~/here; cd ~/here`, wait for a marker, `\x02c`, then `echo in-${PWD##*/}` shows `in-here`
  - done: `cargo test server::core && cargo test server::runtime && cargo test --test session`

## Fresh session
- [ ] 5. Write `docs/decisions/0022-pane-directory.md` from `git diff` + `PLAN.md`; correct `docs/decisions/0011-client-and-socket.md:44-45` and add the lookup to `docs/architecture.md:119-126`
  - done: records shipped behaviour, the `libc` dependency and deviations from `PLAN.md`; `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` passes

# 0004: tmux-style prefix keybindings

Status: accepted (2026-12-24)

**Context.** Terminal apps usually cannot see Super, and direct Alt bindings conflict
with shells and editors. The intended users already know tmux.

**Decision.** Commands follow a prefix key, `Ctrl-b` by default and configurable.

**Consequences.** Few conflicts with programs in panes. Repeated actions such as
scrolling through columns need a repeat mechanism, so the prefix isn't pressed each time.

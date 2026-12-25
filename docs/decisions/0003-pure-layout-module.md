# 0003: Pure layout module

Status: accepted (2026-12-24); the resizing rule amended by
[0024](0024-split-tree.md)

**Context.** Tiling is the core of emaki, and its edge cases (focus after close, resizing) are easy to get wrong.

**Decision.** `layout` is plain data and functions: no I/O, async, clock or terminal
types. Opening a pane resizes only the pane it splits, closing one only the other side of
its split, and focusing none.

**Consequences.** Layout behaviour is testable without a terminal. The server must
turn layout changes into PTY resizes and redraws.

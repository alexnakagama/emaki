# 0003: Pure layout module

Status: accepted (2026-12-24)

**Context.** Scrollable tiling is what makes emaki different, and its edge cases
(focus after close, viewport movement, resizing) are easy to get wrong.

**Decision.** `layout` is plain data and functions: no I/O, async, clock or terminal
types. Opening, closing or focusing a column never resizes the others.

**Consequences.** Layout behaviour is testable without a terminal. The server must
turn layout changes into PTY resizes and redraws.

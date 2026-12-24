# 0001: Client/server from the start

Status: accepted (2026-12-24)

**Context.** A tmux replacement must keep sessions alive after the terminal closes.
Adding detach to a single-process design later means moving most of its state.

**Decision.** A server process owns PTYs and state; a thin client handles input and drawing.

**Consequences.** Detach comes naturally, at the cost of a protocol and process
lifecycle to manage from the first milestone.

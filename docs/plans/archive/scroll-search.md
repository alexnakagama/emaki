Status: done 2026-12-25
# Search in scroll mode
**Goal:** In scroll mode, `/` opens a prompt; `Enter` jumps to the nearest match above, `n`/`N` go on up/down, and matches in view are highlighted.   **ADR:** [0023](../../decisions/0023-search.md); builds on [0014](../../decisions/0014-scrollback.md) and [0017](../../decisions/0017-select-and-copy.md)
## Decisions
- Matching uses `alacritty_terminal`'s `RegexSearch` inside `term` — no new dependency, and it handles wrapped lines and wide characters.
- The query is literal text (metacharacters escaped), ignoring case unless it has an uppercase letter — `RegexSearch::new` already does the case part.
- The prompt text lives in `Keys`, the pattern in `PaneScreen` — as in ADR 0014, the core never learns positions.
- `Scroll` and `Command` stay `Copy`: the query travels as `Action::Search` / `Effect::Search` / `RenderMsg::Search`, while `n`/`N` are `Scroll::MatchUp` / `MatchDown`.
- "No match" is shown by the pane's `[offset/history]` label — only the terminal knows it, and no message back to the core is needed.
- The prompt covers the last row of the frame, not a `Bar` field — it must also show with `status_bar` off.
## Assumptions
- ⚠ `/` searches upwards, unlike vim, because scroll mode starts at the bottom. `n` = up, `N` = down; both wrap around.
- ⚠ The search runs on `Enter`, not while typing.
- In the prompt: lone `Esc`, or `Enter`/`Backspace` on an empty query, returns to scroll mode; `Ctrl-u` clears; the prefix leaves scroll mode; a paste is dropped, as in scroll mode today.
- Leaving scroll mode forgets the pattern. A jump extends an active selection, as other motions do.
- Matches in view are black on yellow (`Indexed(0)` on `Indexed(3)`); the cursor marks the current one.
## Touches
- `src/term.rs`, `src/term/screen.rs` (modify)
- `src/server/render.rs`, `src/server/render/{painter,worker,compose,bar}.rs` (modify), `src/server/render/prompt.rs` (new)
- `src/server/core.rs`, `src/server/core/keys.rs`, `src/server/runtime.rs` (modify)
- `docs/architecture.md` (modify), `docs/decisions/0023-search.md` (new)
## Risks
- A search without a match scans the whole history on the render thread with the terminal locked, stalling that pane's output and all drawing. Time it at 10,000 lines (task 8); cap with `max_lines` if it is noticeable.
- Highlighting runs in every snapshot; one very long wrapped line could make its start point far away, hence the 100-line cap in task 3.

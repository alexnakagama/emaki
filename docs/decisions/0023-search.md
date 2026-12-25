# 0023: Search in scroll mode

Status: accepted (2026-12-25)

**Context.** Scroll mode ([0014](0014-scrollback.md)) could only move by line, page and
word, so finding something in a long history meant reading it.

**Decision.**

- In scroll mode, `/` opens a prompt. `Enter` jumps to the nearest match above the cursor,
  `n` and `N` go on up and down, and both directions wrap around. `/` searches upwards,
  unlike in vim, because scroll mode starts at the bottom.
- The search runs on `Enter`, not while typing.
- The query is literal text, ignoring case unless it has an uppercase letter.
- Matching uses `alacritty_terminal`'s `RegexSearch` inside `term`, with the query escaped.
  It needs no new dependency and handles wrapped lines and wide characters.
- The prompt text lives in `Keys` and the pattern in `PaneScreen`. As in 0014, the core
  never learns positions. The query travels as `Action::Search`, `Effect::Search` and
  `RenderMsg::Search`, so `Scroll` stays `Copy`. `n` and `N` are `Scroll` steps.
- At the prompt, `Enter` or `Backspace` on an empty query, or a lone `Esc`, returns to
  scroll mode. `Ctrl-u` clears, the prefix leaves scroll mode, and a paste is dropped. Keys
  that are not text do nothing.
- Matches in view are black on yellow (palette 0 on 3), under the selection. The cursor
  marks the current one. A jump extends a selection, as other motions do.
- A failed search shows `no match [offset/history]` in the pane's position label until the
  next step. Only the terminal knows the result, so no message goes back to the core.
- The prompt covers the last row of the frame and is not part of the status bar, so it also
  shows with `status-bar` off.
- Leaving scroll mode forgets the pattern.

**Timing.** A search without a match scans the whole history on the render thread with the
terminal locked, stalling that pane's output and all drawing. In a release build, one miss
over 10,000 full lines took 14 ms at 80 columns and 31 ms at 200. This is not noticeable,
so there is no separate limit on how far a search goes.

**Deviations from the plan.** None in behaviour. `Scene.prompt` made `Effect` large enough
to trip clippy's `large_enum_variant`, which is allowed there rather than boxing the scene.

**Consequences.**

- The time of a miss grows with `scrollback`, which can be set up to 1,000,000 lines
  ([0015](0015-configuration.md)).
- Matches are looked for on every frame of a pane being scrolled. A wrapped line is followed
  at most 100 lines outside the view, so a longer one can lose highlights.
- A query too long to compile does nothing, without saying so.
- A query is not kept: `/` starts empty, and there is no history of queries.
- The mouse stays live at the prompt. A click on another pane closes it and leaves scroll
  mode.
- The search keys cannot be configured, as with the other keys of scroll mode.
- There is no regular expression search and no search while typing.

//! The render side of a pane: copying and resizing its terminal.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::event_loop::Msg;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::CursorShape;

use super::listener::Listener;
use super::{Cursor, Modes, Screen, Size, Snapshot, cell};

/// The handle that reads and resizes a pane's terminal. It locks the terminal,
/// so it belongs on the render thread.
pub struct PaneScreen {
    term: Arc<FairMutex<Term<Listener>>>,
    listener: Listener,
}

impl PaneScreen {
    pub(super) fn new(size: Size, scrollback: usize, listener: Listener) -> Self {
        let size = clamp(size);
        let config = Config {
            scrolling_history: scrollback,
            ..Config::default()
        };
        let term = Term::new(config, &term_size(size), listener.clone());
        Self {
            term: Arc::new(FairMutex::new(term)),
            listener,
        }
    }

    /// The terminal, for the thread that feeds it.
    pub(super) fn term(&self) -> Arc<FairMutex<Term<Listener>>> {
        self.term.clone()
    }
}

/// The backend panics on a wide character in a 1-column grid.
pub(super) fn clamp(size: Size) -> Size {
    Size {
        cols: size.cols.max(2),
        rows: size.rows.max(1),
    }
}

/// The size as the PTY takes it. Pixel sizes are unknown.
pub(super) fn window_size(size: Size) -> WindowSize {
    WindowSize {
        num_cols: size.cols,
        num_lines: size.rows,
        cell_width: 0,
        cell_height: 0,
    }
}

fn term_size(size: Size) -> TermSize {
    TermSize::new(size.cols.into(), size.rows.into())
}

impl Screen for PaneScreen {
    fn snapshot(&mut self, into: &mut Snapshot) {
        // Cleared before locking, so output parsed after the copy wakes us again.
        self.listener.dirty().store(false, Ordering::Release);
        let term = self.term.lock();
        let content = term.renderable_content();

        // Both came from `u16`s, and the cursor lies inside them.
        into.size = Size {
            cols: term.columns() as u16,
            rows: term.screen_lines() as u16,
        };
        into.cells.clear();
        into.cells
            .extend(content.display_iter.map(|item| cell::convert(item.cell)));
        let point = content.cursor.point;
        into.cursor = (content.cursor.shape != CursorShape::Hidden).then(|| Cursor {
            col: point.column.0 as u16,
            row: (point.line.0 + content.display_offset as i32) as u16,
        });
        into.modes = Modes {
            app_cursor: content.mode.contains(TermMode::APP_CURSOR),
            app_keypad: content.mode.contains(TermMode::APP_KEYPAD),
            bracketed_paste: content.mode.contains(TermMode::BRACKETED_PASTE),
            focus_events: content.mode.contains(TermMode::FOCUS_IN_OUT),
        };
    }

    fn resize(&mut self, size: Size) {
        let size = clamp(size);
        self.term.lock().resize(term_size(size));
        // Absent only without a PTY; a failed send means the pane is gone.
        if let Some(sender) = self.listener.sender().get() {
            let _ = sender.send(Msg::Resize(window_size(size)));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use alacritty_terminal::event::{Event, EventListener};
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;
    use crate::term::{CellWidth, Color, PaneEvent};

    fn screen(cols: u16, rows: u16) -> (PaneScreen, Receiver<PaneEvent>) {
        let (tx, rx) = channel();
        let listener = Listener::new(Arc::new(move |event| tx.send(event).unwrap()));
        (PaneScreen::new(Size { cols, rows }, 100, listener), rx)
    }

    fn feed(screen: &PaneScreen, bytes: &str) {
        let mut parser: Processor = Processor::new();
        parser.advance(&mut *screen.term.lock(), bytes.as_bytes());
    }

    fn snapshot(screen: &mut PaneScreen) -> Snapshot {
        let mut snapshot = Snapshot::default();
        screen.snapshot(&mut snapshot);
        snapshot
    }

    /// The rows as text, trailing blanks and spacers removed.
    fn text(snapshot: &Snapshot) -> Vec<String> {
        snapshot
            .cells
            .chunks(snapshot.size.cols.into())
            .map(|row| {
                let row: String = row
                    .iter()
                    .filter(|cell| cell.width != CellWidth::Spacer)
                    .map(|cell| cell.ch)
                    .collect();
                row.trim_end().to_owned()
            })
            .collect()
    }

    #[test]
    fn text_and_cursor() {
        let (mut screen, _rx) = screen(10, 3);
        feed(&screen, "one\r\ntwo");
        let got = snapshot(&mut screen);
        assert_eq!(got.size, Size { cols: 10, rows: 3 });
        assert_eq!(got.cells.len(), 30);
        assert_eq!(text(&got), ["one", "two", ""]);
        assert_eq!(got.cursor, Some(Cursor { col: 3, row: 1 }));
    }

    #[test]
    fn wide_and_combining_characters() {
        let (mut screen, _rx) = screen(10, 1);
        feed(&screen, "漢e\u{301}");
        let got = snapshot(&mut screen);
        assert_eq!(got.cells[0].width, CellWidth::Wide);
        assert_eq!(got.cells[1].width, CellWidth::Spacer);
        assert_eq!(got.cells[2].zerowidth.as_deref(), Some(&['\u{301}'][..]));
    }

    #[test]
    fn colors() {
        let (mut screen, _rx) = screen(10, 1);
        feed(&screen, "\x1b[31;48;2;1;2;3mx");
        let got = snapshot(&mut screen);
        assert_eq!(got.cells[0].fg, Color::Indexed(1));
        assert_eq!(got.cells[0].bg, Color::Rgb(1, 2, 3));
    }

    #[test]
    fn hidden_cursor_and_modes() {
        let (mut screen, _rx) = screen(10, 1);
        feed(&screen, "\x1b[?25l\x1b[?1h\x1b=\x1b[?2004h\x1b[?1004h");
        let got = snapshot(&mut screen);
        assert_eq!(got.cursor, None);
        let all = Modes {
            app_cursor: true,
            app_keypad: true,
            bracketed_paste: true,
            focus_events: true,
        };
        assert_eq!(got.modes, all);
    }

    #[test]
    fn alternate_screen() {
        let (mut screen, _rx) = screen(10, 2);
        feed(&screen, "shell\x1b[?1049h\x1b[Heditor");
        assert_eq!(text(&snapshot(&mut screen)), ["editor", ""]);
        feed(&screen, "\x1b[?1049l");
        assert_eq!(text(&snapshot(&mut screen)), ["shell", ""]);
    }

    #[test]
    fn resize_reflows() {
        let (mut screen, _rx) = screen(10, 3);
        feed(&screen, "abcdefgh\r\n$ ");
        screen.resize(Size { cols: 4, rows: 3 });
        // The first half moves to history; the cursor keeps its line.
        assert_eq!(text(&snapshot(&mut screen)), ["efgh", "$", ""]);
        screen.resize(Size { cols: 10, rows: 3 });
        assert_eq!(text(&snapshot(&mut screen)), ["abcdefgh", "$", ""]);
    }

    #[test]
    fn sizes_are_clamped() {
        let (mut screen, _rx) = screen(1, 0);
        feed(&screen, "漢");
        assert_eq!(snapshot(&mut screen).size, Size { cols: 2, rows: 1 });
        screen.resize(Size { cols: 0, rows: 0 });
        assert_eq!(snapshot(&mut screen).size, Size { cols: 2, rows: 1 });
    }

    #[test]
    fn snapshot_rearms_the_dirty_event() {
        let (mut screen, rx) = screen(10, 1);
        screen.listener.send_event(Event::Wakeup);
        screen.listener.send_event(Event::Wakeup);
        snapshot(&mut screen);
        screen.listener.send_event(Event::Wakeup);
        assert_eq!(rx.try_iter().count(), 2);
    }
}

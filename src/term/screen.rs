//! The render side of a pane: copying and resizing its terminal.

use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll as GridScroll};
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Cell as GridCell;
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{ClipboardType, Config, Term, TermMode, viewport_to_point};
use alacritty_terminal::vi_mode::ViMotion;
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle as BackendCursorStyle};

use super::graphics::{Images, SharedImages};
use super::listener::Listener;
use super::{
    Cell, CellSize, Color, Cursor, CursorStyle, Highlight, ImageCell, Modes, MouseModes, Reports,
    Screen, Scroll, ScrollPosition, Size, Snapshot, cell, diacritic_index,
};

/// How far outside the view a wrapped line is followed to find its matches.
const MAX_WRAPPED_LINES: i32 = 100;

/// Stands for "no style asked for": no escape sequence can ask for this shape,
/// and the backend otherwise reports an unset style as its default.
const UNSET_CURSOR: BackendCursorStyle = BackendCursorStyle {
    shape: CursorShape::HollowBlock,
    blinking: false,
};

/// The handle that reads and resizes a pane's terminal. It locks the terminal,
/// so it belongs on the render thread.
pub struct PaneScreen {
    term: Arc<FairMutex<Term<Listener>>>,
    listener: Listener,
    /// Looked up for placeholders, and filled by the pane's thread.
    images: SharedImages,
    /// Whether the view may be away from the live screen.
    scrolling: bool,
    /// The mouse modes the owner was last told of.
    mouse: MouseModes,
    /// What was last searched for, until scrolling ends.
    pattern: Option<RegexSearch>,
    /// Whether the last step was a search that matched nothing.
    missed: bool,
    highlight: Highlight,
}

impl PaneScreen {
    pub(super) fn new(
        size: Size,
        scrollback: usize,
        highlight: Highlight,
        listener: Listener,
    ) -> Self {
        let size = clamp(size);
        let config = Config {
            scrolling_history: scrollback,
            default_cursor_style: UNSET_CURSOR,
            // The cursor of scroll mode is ours, not the program's.
            vi_mode_cursor_style: Some(UNSET_CURSOR),
            kitty_keyboard: true,
            ..Config::default()
        };
        let term = Term::new(config, &term_size(size), listener.clone());
        // There is no sender yet, so this only records the size.
        listener.resize(size);
        Self {
            term: Arc::new(FairMutex::new(term)),
            listener,
            images: SharedImages::default(),
            scrolling: false,
            mouse: MouseModes::default(),
            pattern: None,
            missed: false,
            highlight,
        }
    }

    /// The terminal, for the thread that feeds it.
    pub(super) fn term(&self) -> Arc<FairMutex<Term<Listener>>> {
        self.term.clone()
    }

    /// The images, for the thread that receives them.
    pub(super) fn images(&self) -> SharedImages {
        self.images.clone()
    }
}

/// A placeholder cell of a snapshot, as the program wrote it.
struct Placeholder {
    /// Its index in the cells.
    at: usize,
    fg: Color,
    underline: Color,
    bg: Color,
    /// The row, the column and the most significant byte of the image's id.
    written: [Option<u16>; 3],
}

impl Placeholder {
    fn new(at: usize, cell: &GridCell) -> Self {
        let mut written = [None; 3];
        let marks = cell.zerowidth().unwrap_or_default();
        for (slot, &mark) in written.iter_mut().zip(marks) {
            *slot = diacritic_index(mark);
        }
        Self {
            at,
            fg: cell::color(cell.fg),
            underline: cell.underline_color().map_or(Color::Default, cell::color),
            bg: cell::color(cell.bg),
            written,
        }
    }
}

/// An id written as a colour.
fn colour_number(color: Color) -> Option<u32> {
    match color {
        Color::Default => None,
        Color::Indexed(index) => Some(index.into()),
        Color::Rgb(r, g, b) => Some(u32::from_be_bytes([0, r, g, b])),
    }
}

/// Puts the image cells in place of the placeholders, which are in the order of
/// their cells. What a placeholder leaves out, it takes from the one to its
/// left; those of an unknown image or row stay blank.
fn resolve(cells: &mut [Cell], cols: usize, placeholders: &[Placeholder], images: &Images) {
    // The one before, with its row, column and most significant byte.
    let mut before: Option<(&Placeholder, u16, u16, u16)> = None;
    for placeholder in placeholders {
        let left = before.filter(|(left, ..)| {
            left.at + 1 == placeholder.at
                && !placeholder.at.is_multiple_of(cols)
                && left.fg == placeholder.fg
                && left.underline == placeholder.underline
        });
        let [row, col, high] = placeholder.written;
        let found = match (row, col, left) {
            (None, _, Some((_, row, col, high))) => Some((row, col.saturating_add(1), high)),
            (None, _, None) => None,
            (Some(row), None, left) => Some(match left {
                Some((_, last, col, high)) if last == row => (row, col.saturating_add(1), high),
                _ => (row, 0, 0),
            }),
            (Some(row), Some(col), left) => {
                let inherited = left
                    .filter(|&(_, last, before, _)| {
                        last == row && before.checked_add(1) == Some(col)
                    })
                    .map(|(_, _, _, high)| high);
                Some((row, col, high.or(inherited).unwrap_or(0)))
            }
        };
        before = found.map(|(row, col, high)| (placeholder, row, col, high));
        let Some((row, col, high)) = found else {
            continue;
        };
        let (Some(low), Ok(high)) = (colour_number(placeholder.fg), u8::try_from(high)) else {
            continue;
        };
        // 256 colours and 24 bits both leave the top byte to the third mark.
        let id = u32::from(high) << 24 | low;
        let placement = colour_number(placeholder.underline).unwrap_or(0);
        let Some((image, placement)) = images.get(id, placement) else {
            continue;
        };
        let cell = &mut cells[placeholder.at];
        // Without the highlights of scroll mode.
        cell.bg = placeholder.bg;
        cell.image = Some(ImageCell {
            image,
            placement,
            row,
            col,
        });
    }
}

/// The backend panics on a wide character in a 1-column grid.
pub(super) fn clamp(size: Size) -> Size {
    Size {
        cols: size.cols.max(2),
        rows: size.rows.max(1),
    }
}

/// The size as the PTY takes it.
pub(super) fn window_size(size: Size, cell: CellSize) -> WindowSize {
    WindowSize {
        num_cols: size.cols,
        num_lines: size.rows,
        cell_width: cell.width,
        cell_height: cell.height,
    }
}

/// Keeps the cursor in view. The backend leaves it where it was when a program
/// swaps to the alternate screen, which has no history, and then indexes there.
fn clamp_cursor(term: &mut Term<Listener>) {
    term.scroll_display(GridScroll::Delta(0));
}

/// Moves the view and the cursor by `lines`, upwards if positive.
fn page(term: &mut Term<Listener>, lines: i32) {
    let cursor = term.vi_mode_cursor.scroll(term, lines);
    term.vi_mode_cursor = cursor;
    term.scroll_display(GridScroll::Delta(lines));
}

/// Starts a selection at the cursor. One of the same kind is cleared instead,
/// and one of another kind keeps its start.
fn select(term: &mut Term<Listener>, ty: SelectionType) {
    let cursor = term.vi_mode_cursor.point;
    term.selection = match term.selection.take() {
        Some(selection) if selection.ty == ty => None,
        selection => {
            let mut selection = selection.unwrap_or_else(|| Selection::new(ty, cursor, Side::Left));
            selection.ty = ty;
            // Without this both end cells are left out.
            selection.include_all();
            Some(selection)
        }
    };
}

/// The grid point shown at a cell of the view, or the nearest one.
fn view_point(term: &Term<Listener>, col: i32, row: i32) -> Point {
    // Both bounds came from `u16`s and are at least 1.
    let col = col.clamp(0, term.columns() as i32 - 1) as usize;
    let row = row.clamp(0, term.screen_lines() as i32 - 1) as usize;
    let offset = term.grid().display_offset();
    viewport_to_point(offset, Point::new(row, Column(col)))
}

fn select_from(term: &mut Term<Listener>, col: u16, row: u16) {
    term.selection = None;
    let point = view_point(term, col.into(), row.into());
    term.vi_goto_point(point);
    let mut selection = Selection::new(SelectionType::Simple, point, Side::Left);
    // An empty selection is not moved with the cursor.
    selection.include_all();
    term.selection = Some(selection);
}

fn select_to(term: &mut Term<Listener>, col: i32, row: i32) {
    if row < 0 {
        page(term, 1);
    } else if row >= term.screen_lines() as i32 {
        page(term, -1);
    }
    let point = view_point(term, col, row);
    term.vi_goto_point(point);
}

/// Takes the cursor to the start of the next match, looking past its own cell.
/// Returns whether there was one.
fn jump(term: &mut Term<Listener>, regex: &mut RegexSearch, direction: Direction) -> bool {
    let cursor = term.vi_mode_cursor.point;
    let origin = match direction {
        Direction::Left => cursor.sub(term, Boundary::None, 1),
        Direction::Right => cursor.add(term, Boundary::None, 1),
    };
    let found = term.search_next(regex, origin, direction, Side::Left, None);
    if let Some(found) = &found {
        term.vi_goto_point(*found.start());
    }
    found.is_some()
}

/// The matches that touch the view, in order.
fn matches_in_view(term: &Term<Listener>, regex: &mut RegexSearch) -> Vec<Match> {
    // Both came from `u16`s or the history limit.
    let top = Line(-(term.grid().display_offset() as i32));
    let bottom = top + (term.screen_lines() as i32 - 1);
    let mut start = term.line_search_left(Point::new(top, Column(0)));
    let mut end = term.line_search_right(Point::new(bottom, Column(0)));
    start.line = start.line.max(top - MAX_WRAPPED_LINES);
    end.line = end.line.min(bottom + MAX_WRAPPED_LINES);
    RegexIter::new(start, end, Direction::Right, term, regex).collect()
}

/// `text` as a pattern that matches only itself. Other characters must be left
/// alone: `\<`, for one, is a word boundary.
fn escape(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len());
    for ch in text.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(ch) {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern
}

/// The backend holds the protocol's flags in consecutive bits, in the protocol's order.
fn keyboard_flags(mode: TermMode) -> u8 {
    let first = TermMode::DISAMBIGUATE_ESC_CODES.bits().trailing_zeros();
    ((mode & TermMode::KITTY_KEYBOARD_PROTOCOL).bits() >> first) as u8
}

fn mouse_modes(mode: TermMode) -> MouseModes {
    let reports = if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
        Reports::Drags
    } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
        Reports::Clicks
    } else {
        Reports::Off
    };
    let wheel_keys = mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL);
    MouseModes {
        reports,
        sgr: mode.contains(TermMode::SGR_MOUSE),
        wheel_keys,
        // Only the arrow keys depend on it.
        app_cursor: wheel_keys && mode.contains(TermMode::APP_CURSOR),
    }
}

fn cursor_style(style: BackendCursorStyle) -> Option<CursorStyle> {
    let shape = match style.shape {
        CursorShape::Block => super::CursorShape::Block,
        CursorShape::Underline => super::CursorShape::Underline,
        CursorShape::Beam => super::CursorShape::Bar,
        // `HollowBlock` is `UNSET_CURSOR`; a style is never `Hidden`.
        CursorShape::HollowBlock | CursorShape::Hidden => return None,
    };
    Some(CursorStyle {
        shape,
        blinking: style.blinking,
    })
}

fn term_size(size: Size) -> TermSize {
    TermSize::new(size.cols.into(), size.rows.into())
}

impl Screen for PaneScreen {
    fn set_highlight(&mut self, highlight: Highlight) {
        self.highlight = highlight;
    }

    fn snapshot(&mut self, into: &mut Snapshot) {
        // Cleared before locking, so output parsed after the copy wakes us again.
        self.listener.dirty().store(false, Ordering::Release);
        let mut term = self.term.lock();
        // Done here, not on `Stop`: only the active grid can be scrolled, and the
        // alternate screen may have been up when scrolling stopped.
        if !self.scrolling && term.grid().display_offset() != 0 {
            term.scroll_display(GridScroll::Bottom);
        }
        if self.scrolling {
            clamp_cursor(&mut term);
        }
        let matches = match &mut self.pattern {
            Some(regex) if self.scrolling => matches_in_view(&term, regex),
            _ => Vec::new(),
        };
        let content = term.renderable_content();

        // Both came from `u16`s, and the cursor lies inside them.
        into.size = Size {
            cols: term.columns() as u16,
            rows: term.screen_lines() as u16,
        };
        into.cells.clear();
        let selection = content.selection;
        let at = content.cursor.point;
        let highlight = self.highlight;
        let mut placeholders = Vec::new();
        into.cells
            .extend(content.display_iter.enumerate().map(|(index, item)| {
                if item.cell.c == cell::PLACEHOLDER {
                    placeholders.push(Placeholder::new(index, item.cell));
                }
                let mut cell = cell::convert(item.cell);
                let next = matches.partition_point(|found| *found.end() < item.point);
                if matches
                    .get(next)
                    .is_some_and(|found| found.contains(&item.point))
                {
                    (cell.fg, cell.bg) = (highlight.text, highlight.background);
                }
                // A hidden cursor, so that the ends of the selection are included.
                if selection
                    .is_some_and(|range| range.contains_cell(&item, at, CursorShape::Hidden))
                {
                    match highlight.selection {
                        Some(color) => (cell.bg, cell.attrs.inverse) = (color, false),
                        None => cell.attrs.inverse = !cell.attrs.inverse,
                    }
                }
                cell
            }));
        let point = content.cursor.point;
        into.cursor = (content.cursor.shape != CursorShape::Hidden).then(|| Cursor {
            col: point.column.0 as u16,
            row: (point.line.0 + content.display_offset as i32) as u16,
        });
        // Not `content.cursor.shape`, which is `Hidden` while the cursor is.
        into.cursor_style = cursor_style(term.cursor_style());
        into.modes = Modes {
            app_cursor: content.mode.contains(TermMode::APP_CURSOR),
            app_keypad: content.mode.contains(TermMode::APP_KEYPAD),
            bracketed_paste: content.mode.contains(TermMode::BRACKETED_PASTE),
            focus_events: content.mode.contains(TermMode::FOCUS_IN_OUT),
            keyboard: keyboard_flags(content.mode),
        };
        let bracketed = self.listener.bracketed();
        bracketed.store(into.modes.bracketed_paste, Ordering::Release);
        let focus_events = self.listener.focus_events();
        focus_events.store(into.modes.focus_events, Ordering::Release);
        into.scroll = self.scrolling.then(|| ScrollPosition {
            offset: content.display_offset,
            history: term.history_size(),
            missed: self.missed,
        });
        let mouse = mouse_modes(content.mode);
        drop(term);
        // Not locked before: the store is never held with the terminal.
        if !placeholders.is_empty() {
            let images = self.images.lock().unwrap_or_else(PoisonError::into_inner);
            resolve(
                &mut into.cells,
                into.size.cols.into(),
                &placeholders,
                &images,
            );
        }
        if mouse != self.mouse {
            self.mouse = mouse;
            self.listener.mouse(mouse);
        }
    }

    fn resize(&mut self, size: Size) {
        let size = clamp(size);
        self.term.lock().resize(term_size(size));
        self.listener.resize(size);
    }

    fn scroll(&mut self, scroll: Scroll) {
        self.scrolling = !matches!(scroll, Scroll::Stop | Scroll::Copy);
        self.missed = false;
        let mut term = self.term.lock();
        // The cursor is the backend's vi mode one.
        if term.mode().contains(TermMode::VI) != self.scrolling {
            term.toggle_vi_mode();
        }
        if !self.scrolling || scroll == Scroll::Yank {
            let text = match scroll {
                Scroll::Copy | Scroll::Yank => term.selection_to_string(),
                _ => None,
            };
            term.selection = None;
            if !self.scrolling {
                self.pattern = None;
            }
            // The listener must not be called with the terminal locked here.
            drop(term);
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                let event = Event::ClipboardStore(ClipboardType::Clipboard, text);
                self.listener.send_event(event);
            }
            return;
        }
        clamp_cursor(&mut term);
        // At most `u16::MAX` rows.
        let full = term.screen_lines() as i32;
        let half = (full / 2).max(1);
        let motion = match scroll {
            Scroll::Start | Scroll::Stop | Scroll::Copy | Scroll::Yank => return,
            Scroll::Lines(lines) => return page(&mut term, lines),
            Scroll::SelectFrom { col, row } => return select_from(&mut term, col, row),
            Scroll::SelectTo { col, row } => return select_to(&mut term, col, row),
            Scroll::MatchUp | Scroll::MatchDown => {
                let direction = match scroll {
                    Scroll::MatchUp => Direction::Left,
                    _ => Direction::Right,
                };
                if let Some(regex) = &mut self.pattern {
                    self.missed = !jump(&mut term, regex, direction);
                }
                return;
            }
            Scroll::Select => return select(&mut term, SelectionType::Simple),
            Scroll::SelectLines => return select(&mut term, SelectionType::Lines),
            Scroll::LineUp => ViMotion::Up,
            Scroll::LineDown => ViMotion::Down,
            Scroll::Left => ViMotion::Left,
            Scroll::Right => ViMotion::Right,
            Scroll::NextWord => ViMotion::SemanticRight,
            Scroll::PrevWord => ViMotion::SemanticLeft,
            Scroll::WordEnd => ViMotion::SemanticRightEnd,
            Scroll::LineStart => ViMotion::First,
            Scroll::FirstChar => ViMotion::FirstOccupied,
            Scroll::LineEnd => ViMotion::Last,
            Scroll::HalfUp => return page(&mut term, half),
            Scroll::HalfDown => return page(&mut term, -half),
            Scroll::PageUp => return page(&mut term, full),
            Scroll::PageDown => return page(&mut term, -full),
            Scroll::Top => {
                let top = Point::new(term.topmost_line(), Column(0));
                return term.vi_goto_point(top);
            }
            Scroll::Bottom => {
                let bottom = Point::new(term.bottommost_line(), Column(0));
                return term.vi_goto_point(bottom);
            }
        };
        term.vi_motion(motion);
    }

    fn search(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // Fails only on a pattern too long to compile.
        self.pattern = RegexSearch::new(&escape(text)).ok();
        self.scroll(Scroll::MatchUp);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use alacritty_terminal::vte::ansi::Processor;

    use super::*;
    use crate::term::{CellWidth, Color, CursorShape, CursorStyle, Link, PaneEvent};

    fn screen(cols: u16, rows: u16) -> (PaneScreen, Receiver<PaneEvent>) {
        let (tx, rx) = channel();
        // Some tests drop the receiver, having no use for events.
        let listener = Listener::new(Arc::new(move |event| _ = tx.send(event)));
        let size = Size { cols, rows };
        let screen = PaneScreen::new(size, 100, Highlight::default(), listener);
        (screen, rx)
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
    fn underline_colors() {
        let (mut screen, _rx) = screen(10, 1);
        feed(&screen, "\x1b[4;58;5;200ma\x1b[58:2::1:2:3mb\x1b[59mc");
        let got = snapshot(&mut screen);
        let colors: Vec<_> = got.cells[..3]
            .iter()
            .map(|cell| cell.attrs.underline_color)
            .collect();
        let want = [Color::Indexed(200), Color::Rgb(1, 2, 3), Color::Default];
        assert_eq!(colors, want);
    }

    #[test]
    fn hyperlinks() {
        let (mut screen, _rx) = screen(10, 1);
        feed(
            &screen,
            "\x1b]8;id=a;https://e.com/;x\x1b\\ab\x1b]8;;\x1b\\c",
        );
        feed(&screen, "\x1b]8;;https://e.com\x1b\\de\x1b]8;;\x1b\\");
        let got = snapshot(&mut screen);
        let links: Vec<_> = got.cells.iter().map(|cell| cell.link.as_ref()).collect();
        let named = Link::new("a", "https://e.com/;x");
        assert_eq!(links[0], Some(&named));
        assert_eq!(links[1], Some(&named));
        assert_eq!(links[2], None);
        // One is made up where the program gave none.
        let unnamed = links[3].expect("a link without an id");
        assert_eq!(unnamed.uri(), "https://e.com");
        assert!(!unnamed.id().is_empty());
        assert_eq!(links[4], Some(unnamed));
        assert_eq!(links[5], None);
    }

    /// A screen holding image 42, or 42 + 2^25 for `high`, of 3 by 2 cells.
    fn with_image(id: u32) -> PaneScreen {
        let (screen, _rx) = screen(8, 3);
        let body = format!("a=T,U=1,i={id},f=100,c=3,r=2;AAAA");
        screen
            .images()
            .lock()
            .unwrap()
            .command(body.as_bytes(), false);
        screen
    }

    /// The row and column of each image cell of the first line.
    fn parts(snapshot: &Snapshot) -> Vec<Option<(u16, u16)>> {
        snapshot.cells[..usize::from(snapshot.size.cols)]
            .iter()
            .map(|cell| cell.image.as_ref().map(|part| (part.row, part.col)))
            .collect()
    }

    fn placeholder(marks: &[u16]) -> String {
        let marks = marks.iter().map(|&n| crate::term::diacritic(n).unwrap());
        std::iter::once('\u{10EEEE}').chain(marks).collect()
    }

    #[test]
    fn placeholders_become_image_cells() {
        let mut screen = with_image(42);
        let row = [placeholder(&[1]), placeholder(&[]), placeholder(&[1, 2])].concat();
        feed(&screen, &format!("\x1b[38;5;42;44m{row}\x1b[m|"));
        let got = snapshot(&mut screen);
        assert_eq!(
            parts(&got)[..4],
            [Some((1, 0)), Some((1, 1)), Some((1, 2)), None]
        );
        let first = &got.cells[0];
        assert_eq!((first.ch, first.bg), (' ', Color::Indexed(4)));
        assert_eq!(first.zerowidth, None);
        assert_eq!(got.cells[3].ch, '|');
    }

    #[test]
    fn an_image_id_is_the_colour_and_the_third_mark() {
        let id = 2 << 24 | 0x010203;
        let mut screen = with_image(id);
        let row = [
            placeholder(&[0, 0, 2]),
            placeholder(&[0]),
            placeholder(&[0, 2]),
        ]
        .concat();
        feed(&screen, &format!("\x1b[38;2;1;2;3m{row}"));
        let got = snapshot(&mut screen);
        assert_eq!(parts(&got)[..3], [Some((0, 0)), Some((0, 1)), Some((0, 2))]);
    }

    #[test]
    fn what_cannot_be_told_is_blank() {
        let mut screen = with_image(42);
        // Another image, no row and nothing to the left, another colour to the
        // left, and no placement of that id.
        let alone = placeholder(&[]);
        let rows = [
            format!("\x1b[38;5;41m{}", placeholder(&[0, 0])),
            format!("\x1b[38;5;42m {alone}"),
            format!("{}\x1b[38;5;41m{alone}", placeholder(&[0, 0])),
            format!("\x1b[38;5;42;58;5;7m{}", placeholder(&[0, 0])),
        ];
        feed(&screen, &rows.concat());
        let got = snapshot(&mut screen);
        let want = [None, None, None, Some((0, 0)), None, None];
        assert_eq!(parts(&got)[..6], want);
        assert!(got.cells.iter().all(|cell| cell.ch == ' '));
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
            keyboard: 0,
        };
        assert_eq!(got.modes, all);
    }

    #[test]
    fn keyboard_flags_follow_the_program() {
        let (mut screen, _rx) = screen(10, 1);
        for (bytes, want) in [
            ("\x1b[>1u", 1),
            ("\x1b[=31;1u", 31),
            ("\x1b[?1049h", 0),
            ("\x1b[>8u", 8),
            // The backend keeps what was set out of its stack, so a swap loses it.
            ("\x1b[?1049l", 1),
            ("\x1b[<u", 0),
        ] {
            feed(&screen, bytes);
            assert_eq!(snapshot(&mut screen).modes.keyboard, want, "{bytes:?}");
        }
    }

    fn style(shape: CursorShape, blinking: bool) -> Option<CursorStyle> {
        Some(CursorStyle { shape, blinking })
    }

    #[test]
    fn cursor_style_follows_the_program() {
        let (mut screen, _rx) = screen(10, 1);
        assert_eq!(snapshot(&mut screen).cursor_style, None);
        for (bytes, want) in [
            ("\x1b[1 q", style(CursorShape::Block, true)),
            ("\x1b[2 q", style(CursorShape::Block, false)),
            ("\x1b[3 q", style(CursorShape::Underline, true)),
            ("\x1b[4 q", style(CursorShape::Underline, false)),
            ("\x1b[5 q", style(CursorShape::Bar, true)),
            ("\x1b[6 q", style(CursorShape::Bar, false)),
            ("\x1b[0 q", None),
            ("\x1b[6 q\x1bc", None),
            ("\x1b[?12l", None),
        ] {
            feed(&screen, bytes);
            assert_eq!(snapshot(&mut screen).cursor_style, want, "{bytes:?}");
        }
    }

    #[test]
    fn cursor_style_is_kept_while_hidden() {
        let (mut screen, _rx) = screen(10, 1);
        feed(&screen, "\x1b[6 q\x1b[?25l");
        let got = snapshot(&mut screen);
        assert_eq!(got.cursor, None);
        assert_eq!(got.cursor_style, style(CursorShape::Bar, false));
    }

    #[test]
    fn cursor_style_is_the_default_while_scrolling() {
        let (mut screen, _rx) = screen(10, 1);
        feed(&screen, "\x1b[5 q");
        screen.scroll(Scroll::Start);
        assert_eq!(snapshot(&mut screen).cursor_style, None);
        screen.scroll(Scroll::Stop);
        let got = snapshot(&mut screen).cursor_style;
        assert_eq!(got, style(CursorShape::Bar, true));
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

    /// A 10x4 screen showing lines 7 to 9 and a blank one, with 7 in history.
    fn filled() -> PaneScreen {
        let (screen, _rx) = screen(10, 4);
        for line in 0..10 {
            feed(&screen, &format!("{line}\r\n"));
        }
        screen
    }

    /// The offset and the cursor's row after a step.
    fn after(screen: &mut PaneScreen, step: Scroll) -> (usize, u16) {
        screen.scroll(step);
        let got = snapshot(screen);
        (got.scroll.unwrap().offset, got.cursor.unwrap().row)
    }

    #[test]
    fn scroll_steps_are_clamped() {
        let mut screen = filled();
        assert_eq!(snapshot(&mut screen).scroll, None);
        for (step, want) in [
            (Scroll::Start, (0, 3)),
            (Scroll::LineDown, (0, 3)),
            (Scroll::LineUp, (0, 2)),
            (Scroll::HalfUp, (2, 2)),
            (Scroll::PageUp, (6, 2)),
            (Scroll::LineUp, (6, 1)),
            (Scroll::LineUp, (6, 0)),
            (Scroll::LineUp, (7, 0)),
            (Scroll::LineUp, (7, 0)),
            (Scroll::LineDown, (7, 1)),
            (Scroll::HalfDown, (5, 1)),
            (Scroll::PageDown, (1, 1)),
            (Scroll::PageDown, (0, 3)),
            (Scroll::Top, (7, 0)),
            (Scroll::Bottom, (0, 3)),
        ] {
            assert_eq!(after(&mut screen, step), want, "{step:?}");
        }
        screen.scroll(Scroll::Top);
        assert_eq!(text(&snapshot(&mut screen)), ["0", "1", "2", "3"]);
    }

    #[test]
    fn the_view_moves_only_at_an_edge() {
        let mut screen = filled();
        for row in [2, 1, 0] {
            assert_eq!(after(&mut screen, Scroll::LineUp), (0, row));
        }
        assert_eq!(after(&mut screen, Scroll::LineUp), (1, 0));
        assert_eq!(after(&mut screen, Scroll::LineDown), (1, 1));
    }

    #[test]
    fn the_cursor_moves_along_a_line() {
        let (mut screen, _rx) = screen(20, 1);
        feed(&screen, "  one two");
        screen.scroll(Scroll::Start);
        assert_eq!(
            snapshot(&mut screen).cursor,
            Some(Cursor { col: 9, row: 0 })
        );
        for (step, col) in [
            (Scroll::LineStart, 0),
            (Scroll::FirstChar, 2),
            (Scroll::Right, 3),
            (Scroll::Left, 2),
            (Scroll::NextWord, 6),
            (Scroll::PrevWord, 2),
            (Scroll::WordEnd, 4),
            (Scroll::LineEnd, 8),
        ] {
            screen.scroll(step);
            let cursor = snapshot(&mut screen).cursor;
            assert_eq!(cursor, Some(Cursor { col, row: 0 }), "{step:?}");
        }
    }

    #[test]
    fn scroll_mode_shows_a_cursor_the_program_hid() {
        let mut screen = filled();
        feed(&screen, "\x1b[?25l");
        screen.scroll(Scroll::Start);
        assert!(snapshot(&mut screen).cursor.is_some());
        screen.scroll(Scroll::Stop);
        assert_eq!(snapshot(&mut screen).cursor, None);
    }

    #[test]
    fn the_alternate_screen_takes_the_cursor_from_the_history() {
        let mut screen = filled();
        screen.scroll(Scroll::Top);
        feed(&screen, "\x1b[?1049h");
        // A step before and after the first snapshot.
        screen.scroll(Scroll::Left);
        assert_eq!(
            snapshot(&mut screen).cursor,
            Some(Cursor { col: 0, row: 0 })
        );
        assert_eq!(after(&mut screen, Scroll::LineDown), (0, 1));

        screen.scroll(Scroll::Stop);
        feed(&screen, "\x1b[?1049l");
        screen.scroll(Scroll::Top);
        feed(&screen, "\x1b[?1049h");
        assert_eq!(
            snapshot(&mut screen).cursor,
            Some(Cursor { col: 0, row: 0 })
        );
    }

    #[test]
    fn half_a_page_is_at_least_a_line() {
        let (mut screen, _rx) = screen(10, 1);
        feed(&screen, "a\r\nb\r\nc");
        screen.scroll(Scroll::HalfUp);
        assert_eq!(text(&snapshot(&mut screen)), ["b"]);
    }

    #[test]
    fn view_holds_while_output_arrives() {
        let mut screen = filled();
        screen.scroll(Scroll::PageUp);
        let before = text(&snapshot(&mut screen));
        feed(&screen, "new\r\n");
        let got = snapshot(&mut screen);
        assert_eq!(text(&got), before);
        let position = ScrollPosition {
            offset: 5,
            history: 8,
            missed: false,
        };
        assert_eq!(got.scroll, Some(position));
    }

    #[test]
    fn stop_returns_to_live_output() {
        let mut screen = filled();
        let live = snapshot(&mut screen);
        screen.scroll(Scroll::Top);
        snapshot(&mut screen);
        screen.scroll(Scroll::Stop);
        assert_eq!(snapshot(&mut screen), live);
    }

    #[test]
    fn stop_on_the_alternate_screen_reaches_the_main_one() {
        let mut screen = filled();
        screen.scroll(Scroll::Top);
        feed(&screen, "\x1b[?1049h");
        snapshot(&mut screen);
        screen.scroll(Scroll::Stop);
        snapshot(&mut screen);
        feed(&screen, "\x1b[?1049l");
        assert_eq!(text(&snapshot(&mut screen)), ["7", "8", "9", ""]);
    }

    #[test]
    fn resize_while_scrolled() {
        let mut screen = filled();
        screen.scroll(Scroll::Top);
        screen.resize(Size { cols: 10, rows: 6 });
        let got = snapshot(&mut screen);
        assert_eq!(got.cells.len(), 60);
        let position = got.scroll.unwrap();
        assert!(position.offset <= position.history, "{position:?}");
        screen.scroll(Scroll::Stop);
        assert_eq!(snapshot(&mut screen).scroll, None);
        // The live screen again: two lines came back from history.
        assert_eq!(text(&snapshot(&mut screen)), ["5", "6", "7", "8", "9", ""]);
    }

    /// The highlighted columns of each row.
    fn highlighted(screen: &mut PaneScreen) -> Vec<Vec<usize>> {
        let got = snapshot(screen);
        got.cells
            .chunks(got.size.cols.into())
            .map(|row| {
                let inverse =
                    |(col, cell): (usize, &crate::term::Cell)| cell.attrs.inverse.then_some(col);
                row.iter().enumerate().filter_map(inverse).collect()
            })
            .collect()
    }

    fn steps(screen: &mut PaneScreen, steps: &[Scroll]) {
        for &step in steps {
            screen.scroll(step);
        }
    }

    fn copies(events: &Receiver<PaneEvent>) -> Vec<String> {
        events
            .try_iter()
            .filter_map(|event| match event {
                PaneEvent::Copy(text) => Some(text),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn select_one_cell_and_copy() {
        let (mut screen, rx) = screen(10, 1);
        feed(&screen, "hello");
        steps(&mut screen, &[Scroll::LineStart, Scroll::Select]);
        assert_eq!(highlighted(&mut screen), [vec![0]]);
        screen.scroll(Scroll::Copy);
        assert_eq!(copies(&rx), ["h"]);
        // Back to live output with nothing highlighted.
        assert_eq!(snapshot(&mut screen).scroll, None);
        assert_eq!(highlighted(&mut screen), [Vec::<usize>::new()]);
    }

    #[test]
    fn select_backwards() {
        let (mut screen, rx) = screen(10, 1);
        feed(&screen, "hello");
        steps(
            &mut screen,
            &[Scroll::LineStart, Scroll::WordEnd, Scroll::Select],
        );
        steps(&mut screen, &[Scroll::Left, Scroll::Left]);
        assert_eq!(highlighted(&mut screen), [vec![2, 3, 4]]);
        screen.scroll(Scroll::Copy);
        assert_eq!(copies(&rx), ["llo"]);
    }

    #[test]
    fn select_a_wide_character() {
        let (mut screen, rx) = screen(10, 1);
        feed(&screen, "a漢b");
        steps(
            &mut screen,
            &[Scroll::LineStart, Scroll::Right, Scroll::Select],
        );
        let row = &highlighted(&mut screen)[0];
        assert!(row.contains(&1) && !row.contains(&0) && !row.contains(&3));
        screen.scroll(Scroll::Copy);
        assert_eq!(copies(&rx), ["漢"]);
    }

    #[test]
    fn select_lines_and_switch_kinds() {
        let (mut screen, rx) = screen(10, 2);
        feed(&screen, "one two\r\nthree");
        steps(&mut screen, &[Scroll::SelectLines, Scroll::LineUp]);
        let all: Vec<usize> = (0..10).collect();
        assert_eq!(highlighted(&mut screen), [all.clone(), all.clone()]);

        // The same kind again clears.
        screen.scroll(Scroll::SelectLines);
        let none = Vec::<usize>::new();
        assert_eq!(highlighted(&mut screen), [none.clone(), none.clone()]);

        // The other kind switches, keeping where it started.
        steps(&mut screen, &[Scroll::LineStart, Scroll::Select]);
        steps(&mut screen, &[Scroll::LineDown, Scroll::SelectLines]);
        assert_eq!(highlighted(&mut screen), [all.clone(), all]);
        screen.scroll(Scroll::Copy);
        assert_eq!(copies(&rx), ["one two\nthree\n"]);
    }

    #[test]
    fn select_across_history() {
        let (mut screen, rx) = screen(10, 4);
        for line in 0..10 {
            feed(&screen, &format!("{line}\r\n"));
        }
        steps(&mut screen, &[Scroll::Top, Scroll::Select]);
        steps(&mut screen, &[Scroll::LineDown; 5]);
        screen.scroll(Scroll::Copy);
        assert_eq!(copies(&rx), ["0\n1\n2\n3\n4\n5"]);
    }

    #[test]
    fn selecting_flips_inverse_cells() {
        let (mut screen, _rx) = screen(10, 1);
        feed(&screen, "\x1b[7mab");
        steps(&mut screen, &[Scroll::LineStart, Scroll::Select]);
        assert_eq!(highlighted(&mut screen), [vec![1]]);
    }

    #[test]
    fn copy_without_a_selection_only_leaves() {
        let (mut screen, rx) = screen(10, 1);
        feed(&screen, "hello");
        steps(&mut screen, &[Scroll::Start, Scroll::Copy]);
        assert_eq!(copies(&rx), Vec::<String>::new());
        assert_eq!(snapshot(&mut screen).scroll, None);

        // Nor does `Stop` keep or copy a selection.
        steps(
            &mut screen,
            &[Scroll::LineStart, Scroll::Select, Scroll::Stop],
        );
        steps(&mut screen, &[Scroll::Start, Scroll::Copy]);
        assert_eq!(copies(&rx), Vec::<String>::new());
    }

    #[test]
    fn lines_move_the_view_and_are_clamped() {
        let mut screen = filled();
        for (lines, offset) in [(3, 3), (-1, 2), (100, 7), (-100, 0)] {
            screen.scroll(Scroll::Lines(lines));
            let position = snapshot(&mut screen).scroll.unwrap();
            assert_eq!(position.offset, offset, "{lines}");
        }
    }

    #[test]
    fn select_between_cells_and_yank() {
        let (mut screen, rx) = screen(10, 2);
        feed(&screen, "one two\r\nthree");
        screen.scroll(Scroll::SelectFrom { col: 4, row: 0 });
        assert_eq!(highlighted(&mut screen), [vec![4], vec![]]);
        screen.scroll(Scroll::SelectTo { col: 1, row: 1 });
        screen.scroll(Scroll::Yank);
        assert_eq!(copies(&rx), ["two\nth"]);
        // Still scrolling, with nothing highlighted.
        assert!(snapshot(&mut screen).scroll.is_some());
        assert_eq!(highlighted(&mut screen), [vec![], Vec::<usize>::new()]);

        // A new start drops the old selection, and coming back keeps one cell.
        screen.scroll(Scroll::SelectFrom { col: 2, row: 0 });
        screen.scroll(Scroll::SelectFrom { col: 4, row: 0 });
        screen.scroll(Scroll::SelectTo { col: 0, row: 0 });
        screen.scroll(Scroll::SelectTo { col: 4, row: 0 });
        screen.scroll(Scroll::Yank);
        assert_eq!(copies(&rx), ["t"]);
    }

    #[test]
    fn selecting_past_an_edge_scrolls_a_line() {
        let (mut screen, rx) = screen(10, 4);
        for line in 0..10 {
            feed(&screen, &format!("{line}\r\n"));
        }
        screen.scroll(Scroll::SelectFrom { col: 9, row: 1 });
        screen.scroll(Scroll::SelectTo { col: -5, row: -3 });
        assert_eq!(snapshot(&mut screen).scroll.unwrap().offset, 1);
        screen.scroll(Scroll::Yank);
        assert_eq!(copies(&rx), ["6\n7\n8"]);

        screen.scroll(Scroll::SelectFrom { col: 0, row: 3 });
        screen.scroll(Scroll::SelectTo { col: 99, row: 4 });
        assert_eq!(snapshot(&mut screen).scroll.unwrap().offset, 0);
        screen.scroll(Scroll::Yank);
        assert_eq!(copies(&rx), ["9\n"]);
    }

    #[test]
    fn mouse_modes_are_sent_when_they_change() {
        let (mut screen, rx) = screen(10, 1);
        let mut after = |bytes: &str| {
            feed(&screen, bytes);
            snapshot(&mut screen);
            let modes = rx.try_iter().filter_map(|event| match event {
                PaneEvent::Mouse(modes) => Some(modes),
                _ => None,
            });
            modes.collect::<Vec<_>>()
        };
        let off = MouseModes::default();
        let clicks = MouseModes {
            reports: Reports::Clicks,
            ..off
        };
        let sgr = MouseModes {
            sgr: true,
            ..clicks
        };
        let drags = MouseModes {
            reports: Reports::Drags,
            ..sgr
        };
        // The form of the arrow keys matters only where the wheel sends them.
        assert_eq!(after("\x1b[?1h"), []);
        assert_eq!(after("\x1b[?1000h"), [clicks]);
        assert_eq!(after("x"), []);
        assert_eq!(after("\x1b[?1006h"), [sgr]);
        assert_eq!(after("\x1b[?1002h"), [drags]);
        assert_eq!(after("\x1b[?1003h"), []);
        assert_eq!(after("\x1b[?1003l\x1b[?1006l"), [off]);

        let keys = MouseModes {
            wheel_keys: true,
            app_cursor: true,
            ..off
        };
        assert_eq!(after("\x1b[?1049h"), [keys]);
        assert_eq!(after("\x1b[?1007l"), [off]);
    }

    /// Where the cursor is in the view.
    fn cursor(screen: &mut PaneScreen) -> (u16, u16) {
        let cursor = snapshot(screen).cursor.unwrap();
        (cursor.col, cursor.row)
    }

    #[test]
    fn search_goes_up_and_down_and_wraps_around() {
        let (mut screen, _rx) = screen(10, 4);
        feed(&screen, "ab\r\nx\r\nab\r\n");
        screen.search("ab");
        assert_eq!(cursor(&mut screen), (0, 2));
        screen.scroll(Scroll::MatchUp);
        assert_eq!(cursor(&mut screen), (0, 0));
        screen.scroll(Scroll::MatchUp);
        assert_eq!(cursor(&mut screen), (0, 2));
        screen.scroll(Scroll::MatchDown);
        assert_eq!(cursor(&mut screen), (0, 0));
        screen.scroll(Scroll::MatchDown);
        assert_eq!(cursor(&mut screen), (0, 2));
    }

    #[test]
    fn search_reaches_into_the_history() {
        let mut screen = filled();
        screen.search("1");
        let got = snapshot(&mut screen);
        assert_eq!(text(&got)[usize::from(got.cursor.unwrap().row)], "1");
        assert!(got.scroll.unwrap().offset > 0);
    }

    #[test]
    fn search_is_literal() {
        let (mut screen, _rx) = screen(20, 3);
        feed(&screen, "a.b axb\r\n<(a|b)>\\\r\n");
        screen.search("a.b");
        assert_eq!(cursor(&mut screen), (0, 0));
        screen.search("<(a|b)>\\");
        assert_eq!(cursor(&mut screen), (0, 1));
    }

    #[test]
    fn search_ignores_case_without_an_uppercase_letter() {
        let (mut screen, _rx) = screen(20, 2);
        feed(&screen, "Ab AB ab\r\n");
        screen.search("ab");
        screen.scroll(Scroll::MatchUp);
        assert_eq!(cursor(&mut screen), (3, 0));
        screen.search("Ab");
        assert_eq!(cursor(&mut screen), (0, 0));
    }

    #[test]
    fn search_past_wide_characters() {
        let (mut screen, _rx) = screen(10, 2);
        feed(&screen, "漢a漢漢\r\n");
        screen.search("漢");
        assert_eq!(cursor(&mut screen), (5, 0));
        screen.scroll(Scroll::MatchUp);
        assert_eq!(cursor(&mut screen), (3, 0));
        screen.scroll(Scroll::MatchUp);
        assert_eq!(cursor(&mut screen), (0, 0));
        screen.scroll(Scroll::MatchDown);
        assert_eq!(cursor(&mut screen), (3, 0));
        screen.scroll(Scroll::MatchDown);
        assert_eq!(cursor(&mut screen), (5, 0));
    }

    #[test]
    fn search_across_a_wrapped_line() {
        let (mut screen, _rx) = screen(4, 3);
        feed(&screen, "abcdef\r\n");
        screen.search("cdef");
        assert_eq!(cursor(&mut screen), (2, 0));
    }

    #[test]
    fn search_extends_a_selection() {
        let (mut screen, rx) = screen(10, 2);
        feed(&screen, "one two\r\n");
        screen.search("zzz");
        steps(
            &mut screen,
            &[Scroll::LineUp, Scroll::LineEnd, Scroll::Select],
        );
        screen.search("two");
        screen.scroll(Scroll::Copy);
        assert_eq!(copies(&rx), ["two"]);
    }

    #[test]
    fn a_failed_search_is_reported_until_the_next_step() {
        let (mut screen, _rx) = screen(10, 2);
        feed(&screen, "ab\r\n");
        let missed = |screen: &mut PaneScreen| snapshot(screen).scroll.unwrap().missed;
        screen.search("zz");
        assert!(missed(&mut screen));
        screen.scroll(Scroll::MatchDown);
        assert!(missed(&mut screen));
        screen.scroll(Scroll::LineUp);
        assert!(!missed(&mut screen));
        screen.search("ab");
        assert!(!missed(&mut screen));
    }

    /// The columns of each row drawn as a match.
    fn matched(screen: &mut PaneScreen) -> Vec<Vec<usize>> {
        let got = snapshot(screen);
        got.cells
            .chunks(got.size.cols.into())
            .map(|row| {
                let found = |(col, cell): (usize, &crate::term::Cell)| {
                    let colors = (cell.fg, cell.bg);
                    (colors == (Color::Indexed(0), Color::Indexed(3))).then_some(col)
                };
                row.iter().enumerate().filter_map(found).collect()
            })
            .collect()
    }

    #[test]
    fn matches_in_view_are_highlighted_while_scrolling() {
        let (mut screen, _rx) = screen(10, 3);
        feed(&screen, "ab cd ab\r\n\x1b[31mab\r\n");
        screen.search("ab");
        assert_eq!(matched(&mut screen), [vec![0, 1, 6, 7], vec![0, 1], vec![]]);
        // The selection is drawn over them.
        screen.scroll(Scroll::Select);
        assert_eq!(highlighted(&mut screen)[1], [0]);
        screen.scroll(Scroll::Stop);
        assert_eq!(matched(&mut screen), vec![Vec::<usize>::new(); 3]);
    }

    #[test]
    fn highlights_take_the_chosen_colors() {
        let (mut screen, _rx) = screen(4, 1);
        screen.highlight = Highlight {
            text: Color::Indexed(7),
            background: Color::Indexed(4),
            selection: Some(Color::Rgb(1, 2, 3)),
        };
        feed(&screen, "\x1b[7mab\x1b[0mab");
        screen.search("ab");
        let got = snapshot(&mut screen);
        let colors = (got.cells[0].fg, got.cells[0].bg);
        assert_eq!(colors, (Color::Indexed(7), Color::Indexed(4)));
        screen.scroll(Scroll::Top);
        screen.scroll(Scroll::Select);
        let selected = &snapshot(&mut screen).cells[0];
        assert_eq!(selected.bg, Color::Rgb(1, 2, 3));
        assert!(!selected.attrs.inverse);
    }

    #[test]
    fn highlights_change_in_an_open_screen() {
        let (mut screen, _rx) = screen(4, 1);
        feed(&screen, "ab");
        screen.search("ab");
        snapshot(&mut screen);
        screen.set_highlight(Highlight {
            text: Color::Indexed(7),
            background: Color::Indexed(4),
            selection: None,
        });
        let got = snapshot(&mut screen);
        let colors = (got.cells[0].fg, got.cells[0].bg);
        assert_eq!(colors, (Color::Indexed(7), Color::Indexed(4)));
    }

    #[test]
    fn a_match_that_starts_above_the_view_is_highlighted() {
        let (mut screen, _rx) = screen(4, 2);
        feed(&screen, "abcdefgh\r\nx");
        screen.search("cdef");
        screen.scroll(Scroll::Bottom);
        screen.scroll(Scroll::Lines(-100));
        assert_eq!(matched(&mut screen), [vec![0, 1], vec![]]);
    }

    #[test]
    fn leaving_forgets_the_pattern() {
        let (mut screen, _rx) = screen(10, 3);
        feed(&screen, "ab\r\n\r\n");
        screen.search("ab");
        steps(&mut screen, &[Scroll::Stop, Scroll::Start, Scroll::MatchUp]);
        assert_eq!(cursor(&mut screen), (0, 2));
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

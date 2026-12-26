//! Turns two frames into the bytes that take a terminal from one to the other.

use std::io::Write;

use super::Frame;
use super::link;
use super::style::{write_image_style, write_style};
use crate::term::{
    Attrs, Cell, CellWidth, Color, CursorShape, CursorStyle, ImageCell, Link, diacritic,
};

// Synchronized output, a hidden cursor, and their ends.
const BEGIN: &[u8] = b"\x1b[?2026h\x1b[?25l";
const END: &[u8] = b"\x1b[?2026l";
/// kitty's Unicode placeholder for a cell of an image.
const PLACEHOLDER: char = '\u{10EEEE}';
const RESET: &[u8] = b"\x1b[0m";
const CLEAR: &[u8] = b"\x1b[0m\x1b[2J";
const SHOW_CURSOR: &[u8] = b"\x1b[?25h";
/// The most bytes of link sequences one update opens, far inside what a frame
/// may hold. Cells past it are drawn without their link.
const MAX_LINKS: usize = 4 << 20;
// Input modes of the host: the focused pane's, pastes always marked, focus
// always reported, and presses, drags and releases of the mouse in SGR form if
// asked for.
const APP_CURSOR: [&[u8]; 2] = [b"\x1b[?1l", b"\x1b[?1h"];
const APP_KEYPAD: [&[u8]; 2] = [b"\x1b>", b"\x1b="];
const BRACKETED_PASTE: &[u8] = b"\x1b[?2004h";
const FOCUS_EVENTS: &[u8] = b"\x1b[?1004h";
const MOUSE: [&[u8]; 2] = [b"\x1b[?1006l\x1b[?1002l", b"\x1b[?1002h\x1b[?1006h"];

/// Appends what turns a terminal showing `prev` into one showing `next`.
/// Without a `prev` of the same size the screen is cleared first and every
/// input mode is set. Equal frames append nothing.
pub fn diff(prev: Option<&Frame>, next: &Frame, out: &mut Vec<u8>) {
    let prev = prev.filter(|prev| prev.size == next.size);
    if prev == Some(next) {
        return;
    }
    out.extend_from_slice(BEGIN);
    write_modes(prev, next, out);
    let blank;
    let prev = match prev {
        Some(prev) => prev,
        None => {
            out.extend_from_slice(CLEAR);
            blank = Frame::blank(next.size);
            &blank
        }
    };
    draw_changes(prev, next, out);
    out.extend_from_slice(RESET);
    if let Some(cursor) = next.cursor {
        move_to(out, cursor.col.into(), cursor.row.into());
        out.extend_from_slice(SHOW_CURSOR);
    }
    out.extend_from_slice(END);
}

/// Writes the input modes that changed, or all of them without a `prev`.
fn write_modes(prev: Option<&Frame>, next: &Frame, out: &mut Vec<u8>) {
    if prev.is_none() {
        out.extend_from_slice(BRACKETED_PASTE);
        out.extend_from_slice(FOCUS_EVENTS);
    }
    if prev.map(|prev| prev.app_cursor) != Some(next.app_cursor) {
        out.extend_from_slice(APP_CURSOR[usize::from(next.app_cursor)]);
    }
    if prev.map(|prev| prev.app_keypad) != Some(next.app_keypad) {
        out.extend_from_slice(APP_KEYPAD[usize::from(next.app_keypad)]);
    }
    if prev.map(|prev| prev.keyboard) != Some(next.keyboard) {
        // Set, not pushed, so that it cannot get out of step. Writing to a
        // `Vec` cannot fail.
        let _ = write!(out, "\x1b[={};1u", next.keyboard);
    }
    if prev.map(|prev| prev.mouse) != Some(next.mouse) {
        out.extend_from_slice(MOUSE[usize::from(next.mouse)]);
    }
    if prev.map(|prev| prev.cursor_style) != Some(next.cursor_style) {
        write_cursor_style(next.cursor_style, out);
    }
}

/// DECSCUSR, where 0 asks for the host's default.
fn write_cursor_style(style: Option<CursorStyle>, out: &mut Vec<u8>) {
    let param = style.map_or(0, |style| {
        let steady = match style.shape {
            CursorShape::Block => 2,
            CursorShape::Underline => 4,
            CursorShape::Bar => 6,
        };
        steady - u8::from(style.blinking)
    });
    // Writing to a `Vec` cannot fail.
    let _ = write!(out, "\x1b[{param} q");
}

fn draw_changes(prev: &Frame, next: &Frame, out: &mut Vec<u8>) {
    let width = usize::from(next.size.cols);
    // Where the host's cursor is, if we can be sure.
    let mut at = None;
    let mut style = None;
    let mut links = Links::default();
    for (index, cell) in next.cells.iter().enumerate() {
        // The wide character before it draws a spacer.
        if cell.width == CellWidth::Spacer {
            continue;
        }
        let cells = if cell.width == CellWidth::Wide { 2 } else { 1 };
        let span = index..index + cells;
        if prev.cells.get(span.clone()) == next.cells.get(span) {
            continue;
        }
        let (col, row) = (index % width, index / width);
        if at != Some((col, row)) {
            move_to(out, col, row);
        }
        let wanted = Style::of(cell);
        if style != Some(wanted) {
            wanted.write(out);
            style = Some(wanted);
        }
        links.switch(cell.link.as_ref(), out);
        // Terminals disagree about widths, so only ASCII is trusted to leave
        // the cursor where we expect.
        at = write_text(out, cell).then_some((col + 1, row));
    }
    links.switch(None, out);
}

/// What one SGR sequence selects.
#[derive(Clone, Copy)]
enum Style<'a> {
    Text(Color, Color, Attrs),
    /// Of an image, over this background.
    Image(&'a ImageCell, Color),
}

impl<'a> Style<'a> {
    fn of(cell: &'a Cell) -> Self {
        match &cell.image {
            Some(image) => Self::Image(image, cell.bg),
            None => Self::Text(cell.fg, cell.bg, cell.attrs),
        }
    }

    fn write(self, out: &mut Vec<u8>) {
        match self {
            Self::Text(fg, bg, attrs) => write_style(out, fg, bg, attrs),
            Self::Image(image, bg) => write_image_style(out, image, bg),
        }
    }
}

impl PartialEq for Style<'_> {
    /// The cells of one placement share a style, whichever part they show.
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Text(fg, bg, attrs), Self::Text(other_fg, other_bg, other_attrs)) => {
                (fg, bg, attrs) == (other_fg, other_bg, other_attrs)
            }
            (Self::Image(image, bg), Self::Image(other, other_bg)) => {
                (image.image.id, image.placement.id, bg)
                    == (other.image.id, other.placement.id, other_bg)
            }
            _ => false,
        }
    }
}

/// The link state of the host, which neither a move nor SGR changes.
#[derive(Default)]
struct Links<'a> {
    /// The link of the cell last drawn, sent or not.
    last: Option<&'a Link>,
    open: bool,
    /// Bytes spent opening links.
    spent: usize,
}

impl<'a> Links<'a> {
    /// Appends what makes the text that follows link to `wanted`.
    fn switch(&mut self, wanted: Option<&'a Link>, out: &mut Vec<u8>) {
        if self.last == wanted {
            return;
        }
        self.last = wanted;
        let sequence = wanted
            .and_then(link::open)
            .filter(|sequence| self.spent + sequence.len() <= MAX_LINKS);
        match sequence {
            Some(sequence) => {
                self.spent += sequence.len();
                out.extend_from_slice(&sequence);
                self.open = true;
            }
            None if self.open => {
                out.extend_from_slice(link::CLOSE);
                self.open = false;
            }
            None => {}
        }
    }
}

/// Writes a cell's characters, control characters as spaces. Returns whether
/// that moved the cursor by exactly one column.
fn write_text(out: &mut Vec<u8>, cell: &Cell) -> bool {
    if let Some(image) = &cell.image {
        match (diacritic(image.row), diacritic(image.col)) {
            (Some(row), Some(col)) => {
                for ch in [PLACEHOLDER, row, col] {
                    push_char(out, ch);
                }
                return false;
            }
            // Too far in for a placeholder to say.
            _ => out.push(b' '),
        }
        return true;
    }
    if cell.ch.is_control() {
        // A space for each column the character covered.
        out.push(b' ');
        if cell.width == CellWidth::Wide {
            out.push(b' ');
        }
    } else {
        push_char(out, cell.ch);
    }
    let zerowidth = cell.zerowidth.as_deref().unwrap_or_default();
    for &ch in zerowidth.iter().filter(|ch| !ch.is_control()) {
        push_char(out, ch);
    }
    cell.width == CellWidth::Narrow && (cell.ch.is_ascii() && zerowidth.iter().all(char::is_ascii))
}

fn push_char(out: &mut Vec<u8>, ch: char) {
    out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
}

/// Positions are 0-based here and 1-based on the wire.
fn move_to(out: &mut Vec<u8>, col: usize, row: usize) {
    // Writing to a `Vec` cannot fail.
    let _ = write!(out, "\x1b[{};{}H", row + 1, col + 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::term::{Cursor, Image, Size, VirtualPlacement};

    /// A one-row frame, where `漢` takes two columns.
    fn frame(row: &str) -> Frame {
        let mut cells = Vec::new();
        for ch in row.chars() {
            let cell = Cell {
                ch,
                ..Cell::default()
            };
            if ch == '漢' {
                cells.push(Cell {
                    width: CellWidth::Wide,
                    ..cell
                });
                cells.push(Cell {
                    width: CellWidth::Spacer,
                    ..Cell::default()
                });
            } else {
                cells.push(cell);
            }
        }
        Frame {
            size: Size {
                cols: cells.len() as u16,
                rows: 1,
            },
            cells,
            cursor: None,
            cursor_style: None,
            app_cursor: false,
            app_keypad: false,
            keyboard: 0,
            mouse: false,
        }
    }

    fn run(prev: Option<&Frame>, next: &Frame) -> String {
        let mut out = Vec::new();
        diff(prev, next, &mut out);
        String::from_utf8(out).unwrap()
    }

    /// The bytes between the fixed start and end of an update.
    fn body(prev: &Frame, next: &Frame) -> String {
        let got = run(Some(prev), next);
        got.strip_prefix("\x1b[?2026h\x1b[?25l")
            .and_then(|got| got.strip_suffix("\x1b[0m\x1b[?2026l"))
            .expect("an update is wrapped")
            .to_owned()
    }

    #[test]
    fn equal_frames_give_nothing() {
        let mut shown = frame("ab");
        shown.cursor = Some(Cursor { col: 1, row: 0 });
        assert_eq!(run(Some(&shown), &shown), "");
    }

    #[test]
    fn the_first_frame_clears_and_skips_blanks() {
        let got = run(None, &frame(" a"));
        assert_eq!(
            got,
            "\x1b[?2026h\x1b[?25l\x1b[?2004h\x1b[?1004h\x1b[?1l\x1b>\x1b[=0;1u\x1b[?1006l\x1b[?1002l\x1b[0 q\
             \x1b[0m\x1b[2J\x1b[1;2H\x1b[0ma\x1b[0m\x1b[?2026l"
        );
    }

    #[test]
    fn a_change_of_mode_alone_is_sent() {
        let plain = frame("ab");
        let mut next = frame("ab");
        next.app_cursor = true;
        assert_eq!(body(&plain, &next), "\x1b[?1h");
        assert_eq!(body(&next, &plain), "\x1b[?1l");
        next.app_cursor = false;
        next.app_keypad = true;
        assert_eq!(body(&plain, &next), "\x1b=");
        assert_eq!(body(&next, &plain), "\x1b>");
        next.app_keypad = false;
        next.keyboard = 31;
        assert_eq!(body(&plain, &next), "\x1b[=31;1u");
        assert_eq!(body(&next, &plain), "\x1b[=0;1u");
        next.keyboard = 0;
        next.mouse = true;
        assert_eq!(body(&plain, &next), "\x1b[?1002h\x1b[?1006h");
        assert_eq!(body(&next, &plain), "\x1b[?1006l\x1b[?1002l");
        next.mouse = false;
        for (shape, blinking, want) in [
            (CursorShape::Block, true, "\x1b[1 q"),
            (CursorShape::Block, false, "\x1b[2 q"),
            (CursorShape::Underline, true, "\x1b[3 q"),
            (CursorShape::Underline, false, "\x1b[4 q"),
            (CursorShape::Bar, true, "\x1b[5 q"),
            (CursorShape::Bar, false, "\x1b[6 q"),
        ] {
            next.cursor_style = Some(CursorStyle { shape, blinking });
            assert_eq!(body(&plain, &next), want);
            assert_eq!(body(&next, &plain), "\x1b[0 q");
        }
    }

    #[test]
    fn a_new_size_clears() {
        let got = run(Some(&frame("abc")), &frame("ab"));
        assert!(got.contains("\x1b[2J"));
        assert!(got.contains("ab"));
    }

    #[test]
    fn neighbours_share_a_move_and_a_style() {
        let got = body(&frame("......"), &frame(".ab.c."));
        assert_eq!(got, "\x1b[1;2H\x1b[0mab\x1b[1;5Hc");
    }

    #[test]
    fn a_change_of_style_alone_is_drawn() {
        let mut next = frame("ab");
        next.cells[1].fg = Color::Indexed(1);
        assert_eq!(body(&frame("ab"), &next), "\x1b[1;2H\x1b[0;31mb");
    }

    #[test]
    fn the_cursor_is_placed_and_shown() {
        let mut next = frame("ab");
        next.cursor = Some(Cursor { col: 1, row: 0 });
        let got = run(Some(&frame("ab")), &next);
        assert!(got.ends_with("\x1b[0m\x1b[1;2H\x1b[?25h\x1b[?2026l"));
    }

    #[test]
    fn a_wide_pair_is_redrawn_together() {
        let mut next = frame("漢.");
        // Only the spacer differs.
        next.cells[1].bg = Color::Indexed(1);
        assert_eq!(body(&frame("漢."), &next), "\x1b[1;1H\x1b[0m漢");
    }

    #[test]
    fn non_ascii_is_followed_by_a_move() {
        let got = body(&frame("...."), &frame("é漢b"));
        assert_eq!(got, "\x1b[1;1H\x1b[0mé\x1b[1;2H漢\x1b[1;4Hb");
    }

    #[test]
    fn combining_characters_follow_their_base() {
        let mut next = frame("e.");
        next.cells[0].zerowidth = Some(Box::from(['\u{301}', '\x07']));
        next.cells[1].ch = 'x';
        let got = body(&frame(".."), &next);
        assert_eq!(got, "\x1b[1;1H\x1b[0me\u{301}\x1b[1;2Hx");
    }

    #[test]
    fn control_characters_become_spaces() {
        let got = body(&frame("..."), &frame("\x1b\u{9b}a"));
        // U+009B is not ASCII, so a move follows it.
        assert_eq!(got, "\x1b[1;1H\x1b[0m  \x1b[1;3Ha");
    }

    #[test]
    fn each_row_is_addressed() {
        let mut next = frame("abcd");
        next.size = Size { cols: 2, rows: 2 };
        let got = body(&Frame::blank(next.size), &next);
        assert_eq!(got, "\x1b[1;1H\x1b[0mab\x1b[2;1Hcd");
    }

    /// A frame of `row` with these cells linked.
    fn linked(row: &str, links: &[(usize, &Link)]) -> Frame {
        let mut frame = frame(row);
        for &(index, link) in links {
            frame.cells[index].link = Some(link.clone());
        }
        frame
    }

    #[test]
    fn neighbours_share_one_opening() {
        let a = Link::new("a", "u");
        let got = body(&frame("..."), &linked("ab.", &[(0, &a), (1, &a)]));
        assert_eq!(got, "\x1b[1;1H\x1b[0m\x1b]8;id=a;u\x1b\\ab\x1b]8;;\x1b\\");
    }

    #[test]
    fn a_link_gives_way_to_another_and_to_plain_text() {
        let (a, b) = (Link::new("a", "u"), Link::new("b", "v"));
        let got = body(&frame("..."), &linked("abc", &[(0, &a), (1, &b)]));
        assert_eq!(
            got,
            "\x1b[1;1H\x1b[0m\x1b]8;id=a;u\x1b\\a\x1b]8;id=b;v\x1b\\b\x1b]8;;\x1b\\c"
        );
    }

    #[test]
    fn a_change_of_link_alone_is_drawn_and_closed_before_the_reset() {
        let a = Link::new("a", "u");
        let got = run(Some(&frame("ab")), &linked("ab", &[(1, &a)]));
        assert_eq!(
            got,
            "\x1b[?2026h\x1b[?25l\x1b[1;2H\x1b[0m\x1b]8;id=a;u\x1b\\b\
             \x1b]8;;\x1b\\\x1b[0m\x1b[?2026l"
        );
        let got = body(&linked("ab", &[(1, &a)]), &frame("ab"));
        assert_eq!(got, "\x1b[1;2H\x1b[0mb");
    }

    #[test]
    fn a_refused_link_closes_the_open_one() {
        let (a, refused) = (Link::new("a", "u"), Link::new("b", ""));
        let got = body(&frame(".."), &linked("ab", &[(0, &a), (1, &refused)]));
        assert_eq!(got, "\x1b[1;1H\x1b[0m\x1b]8;id=a;u\x1b\\a\x1b]8;;\x1b\\b");
    }

    #[test]
    fn links_past_the_limit_are_drawn_plain() {
        // Alternate, so that every cell opens a link.
        let uri = "u".repeat(2000);
        let links = [Link::new("a", &uri), Link::new("b", &uri)];
        let size = Size {
            cols: 100,
            rows: 30,
        };
        let mut next = Frame::blank(size);
        for (index, cell) in next.cells.iter_mut().enumerate() {
            cell.ch = 'x';
            cell.link = Some(links[index % 2].clone());
        }
        let got = body(&Frame::blank(size), &next);
        let each = link::open(&links[0]).unwrap().len();
        assert_eq!(got.matches("\x1b]8;id=").count(), MAX_LINKS / each);
        assert_eq!(got.matches("\x1b]8;;").count(), 1);
        assert_eq!(got.matches('x').count(), next.cells.len());
    }

    /// A cell of image `0x010203`, over red.
    fn image_cell(placement: u32, row: u16, col: u16) -> Cell {
        Cell {
            bg: Color::Indexed(1),
            image: Some(ImageCell {
                image: Arc::new(Image {
                    id: 0x0001_0203,
                    format: 100,
                    width: 0,
                    height: 0,
                    zlib: false,
                    data: Vec::new(),
                }),
                placement: VirtualPlacement {
                    id: placement,
                    cols: 400,
                    rows: 1,
                },
                row,
                col,
            }),
            ..Cell::default()
        }
    }

    #[test]
    fn image_cells_are_placeholders() {
        let mut next = frame("...");
        next.cells[0] = image_cell(0, 0, 0);
        next.cells[1] = image_cell(0, 0, 1);
        next.cells[2] = image_cell(0x0004_0506, 1, 0);
        assert_eq!(
            body(&frame("..."), &next),
            "\x1b[1;1H\x1b[0;58:2::0:0:0;38;2;1;2;3;41m\u{10eeee}\u{305}\u{305}\
             \x1b[1;2H\u{10eeee}\u{305}\u{30d}\
             \x1b[1;3H\x1b[0;58:2::4:5:6;38;2;1;2;3;41m\u{10eeee}\u{30d}\u{305}"
        );
    }

    #[test]
    fn an_image_cell_past_the_last_diacritic_is_a_space() {
        let mut next = frame("..");
        next.cells[0] = image_cell(0, 0, 297);
        next.cells[1] = image_cell(0, 297, 0);
        assert_eq!(
            body(&frame(".."), &next),
            "\x1b[1;1H\x1b[0;58:2::0:0:0;38;2;1;2;3;41m  "
        );
    }
}

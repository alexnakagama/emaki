//! Turns two frames into the bytes that take a terminal from one to the other.

use std::io::Write;

use super::Frame;
use super::style::write_style;
use crate::term::{Cell, CellWidth, CursorShape, CursorStyle};

// Synchronized output, a hidden cursor, and their ends.
const BEGIN: &[u8] = b"\x1b[?2026h\x1b[?25l";
const END: &[u8] = b"\x1b[?2026l";
const RESET: &[u8] = b"\x1b[0m";
const CLEAR: &[u8] = b"\x1b[0m\x1b[2J";
const SHOW_CURSOR: &[u8] = b"\x1b[?25h";
// Input modes of the host: the focused pane's, pastes always marked, and
// presses, drags and releases of the mouse in SGR form if asked for.
const APP_CURSOR: [&[u8]; 2] = [b"\x1b[?1l", b"\x1b[?1h"];
const APP_KEYPAD: [&[u8]; 2] = [b"\x1b>", b"\x1b="];
const BRACKETED_PASTE: &[u8] = b"\x1b[?2004h";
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
    }
    if prev.map(|prev| prev.app_cursor) != Some(next.app_cursor) {
        out.extend_from_slice(APP_CURSOR[usize::from(next.app_cursor)]);
    }
    if prev.map(|prev| prev.app_keypad) != Some(next.app_keypad) {
        out.extend_from_slice(APP_KEYPAD[usize::from(next.app_keypad)]);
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
        let wanted = (cell.fg, cell.bg, cell.attrs);
        if style != Some(wanted) {
            write_style(out, cell.fg, cell.bg, cell.attrs);
            style = Some(wanted);
        }
        // Terminals disagree about widths, so only ASCII is trusted to leave
        // the cursor where we expect.
        at = write_text(out, cell).then_some((col + 1, row));
    }
}

/// Writes a cell's characters, control characters as spaces. Returns whether
/// that moved the cursor by exactly one column.
fn write_text(out: &mut Vec<u8>, cell: &Cell) -> bool {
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
    use crate::term::{Color, Cursor, Size};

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
            "\x1b[?2026h\x1b[?25l\x1b[?2004h\x1b[?1l\x1b>\x1b[?1006l\x1b[?1002l\x1b[0 q\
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
}

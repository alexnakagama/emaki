//! Draws a notice over the last rows of the frame.

use unicode_width::UnicodeWidthChar;

use super::Frame;
use super::bar::{colored, write};
use crate::term::{Cell, Color};

/// Writes `lines` over the last rows of `into`, wrapping those too wide for it.
/// Of a notice too tall for the frame the first rows are kept. The cursor is
/// hidden if the notice covers it.
pub(super) fn draw_notice(lines: &[String], accent: Color, into: &mut Frame) {
    let cols = usize::from(into.size.cols);
    if cols == 0 {
        return;
    }
    let rows: Vec<&str> = lines.iter().flat_map(|line| wrap(line, cols)).collect();
    let top = usize::from(into.size.rows).saturating_sub(rows.len());
    for (text, row) in rows.iter().zip(into.cells.chunks_mut(cols).skip(top)) {
        row.fill(Cell::default());
        write(&[colored(text, accent)], 0, row);
    }
    into.cursor = into.cursor.filter(|cursor| usize::from(cursor.row) < top);
}

/// `line` cut into pieces at most `cols` columns wide, one if it is empty. A
/// character wider than that has a piece to itself.
fn wrap(line: &str, cols: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (at, ch) in line.char_indices() {
        let width = ch.width().unwrap_or(0);
        if used + width > cols && used > 0 {
            pieces.push(&line[start..at]);
            (start, used) = (at, 0);
        }
        used += width;
    }
    pieces.push(&line[start..]);
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::{CellWidth, Cursor, Size};

    /// The rows of a frame full of `x` with the cursor on row `cursor`, and
    /// whether the cursor is left.
    fn draw(lines: &[&str], cols: u16, rows: u16, cursor: u16) -> (Vec<String>, bool) {
        let mut frame = Frame::blank(Size { cols, rows });
        frame.cells.fill(Cell {
            ch: 'x',
            ..Cell::default()
        });
        frame.cursor = Some(Cursor {
            col: 0,
            row: cursor,
        });
        let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        draw_notice(&lines, Color::Default, &mut frame);
        let rows = frame.cells.chunks(usize::from(cols.max(1))).map(|row| {
            let row = row.iter().filter(|cell| cell.width != CellWidth::Spacer);
            row.map(|cell| cell.ch).collect()
        });
        (rows.collect(), frame.cursor.is_some())
    }

    #[test]
    fn covers_the_last_rows() {
        let (rows, cursor) = draw(&["ab", "", "c"], 4, 4, 0);
        assert_eq!(rows, ["xxxx", "ab  ", "    ", "c   "]);
        assert!(cursor);
    }

    #[test]
    fn wraps_by_display_width() {
        assert_eq!(draw(&["abcdefg"], 3, 4, 0).0, ["xxx", "abc", "def", "g  "]);
        // A wide character that does not fit moves down whole.
        assert_eq!(draw(&["a漢字"], 4, 2, 0).0, ["a漢 ", "字  "]);
        // A combining mark stays with its character.
        assert_eq!(draw(&["abe\u{301}"], 3, 2, 0).0, ["xxx", "abe"]);
    }

    #[test]
    fn a_tall_notice_keeps_its_first_rows() {
        let (rows, cursor) = draw(&["a", "b", "c"], 2, 2, 0);
        assert_eq!(rows, ["a ", "b "]);
        assert!(!cursor);
    }

    #[test]
    fn hides_a_cursor_it_covers() {
        assert!(!draw(&["a"], 2, 3, 2).1);
        assert!(draw(&["a"], 2, 3, 1).1);
    }

    #[test]
    fn no_lines_or_no_cells_leave_the_frame_alone() {
        assert_eq!(draw(&[], 2, 1, 0), (vec!["xx".to_string()], true));
        assert_eq!(draw(&["a"], 0, 2, 0).0, [] as [&str; 0]);
        assert_eq!(draw(&["a"], 2, 0, 0).0, [] as [&str; 0]);
    }
}

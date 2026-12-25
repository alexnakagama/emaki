//! Draws the search prompt over the last row of the frame.

use unicode_width::UnicodeWidthChar;

use super::Frame;
use super::bar::{colored, plain, write};
use crate::term::{Cell, Color, Cursor};

/// Writes `/query` over the last row of `into` and puts the cursor after it. A
/// query too long for the row shows its end.
pub(super) fn draw_prompt(query: &str, accent: Color, into: &mut Frame) {
    let cols = usize::from(into.size.cols);
    if cols == 0 {
        return;
    }
    let Some(row) = into.cells.chunks_mut(cols).last() else {
        return;
    };
    row.fill(Cell::default());
    // The `/` and the cursor take a cell each.
    let mut room = cols.saturating_sub(2);
    let mut start = query.len();
    for (at, ch) in query.char_indices().rev() {
        let Some(left) = room.checked_sub(ch.width().unwrap_or(0)) else {
            break;
        };
        (room, start) = (left, at);
    }
    let shown = &query[start..];
    write(&[colored("/", accent), plain(shown)], 0, row);
    let col = cols.saturating_sub(2) - room + 1;
    into.cursor = Some(Cursor {
        // Both are within the frame, whose sides are `u16`.
        col: col.min(cols - 1) as u16,
        row: into.size.rows - 1,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::{CellWidth, Size};

    /// The last row, and the column of the cursor, over a frame full of `x`.
    fn draw(query: &str, cols: u16) -> (String, u16) {
        let mut frame = Frame::blank(Size { cols, rows: 2 });
        frame.cells.fill(Cell {
            ch: 'x',
            ..Cell::default()
        });
        draw_prompt(query, Color::Default, &mut frame);
        let (above, row) = frame.cells.split_at(usize::from(cols));
        assert!(above.iter().all(|cell| cell.ch == 'x'));
        let cursor = frame.cursor.unwrap();
        assert_eq!(cursor.row, 1);
        let row = row.iter().filter(|cell| cell.width != CellWidth::Spacer);
        (row.map(|cell| cell.ch).collect(), cursor.col)
    }

    #[test]
    fn covers_the_last_row_with_the_query() {
        assert_eq!(draw("", 6), ("/     ".to_string(), 1));
        assert_eq!(draw("ab", 6), ("/ab   ".to_string(), 3));
        assert_eq!(draw("漢a", 6), ("/漢a  ".to_string(), 4));
    }

    #[test]
    fn a_long_query_shows_its_end() {
        assert_eq!(draw("abcdefg", 6), ("/defg ".to_string(), 5));
        // A wide character that does not fit is left out whole.
        assert_eq!(draw("漢bcd", 6), ("/bcd  ".to_string(), 4));
        assert_eq!(draw("ab", 1), ("/".to_string(), 0));
    }

    #[test]
    fn a_frame_without_cells_is_left_alone() {
        for size in [Size { cols: 0, rows: 2 }, Size { cols: 4, rows: 0 }] {
            let mut frame = Frame::blank(size);
            draw_prompt("a", Color::Default, &mut frame);
            assert_eq!(frame.cursor, None, "{size:?}");
        }
    }
}

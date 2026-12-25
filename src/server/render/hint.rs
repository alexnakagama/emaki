//! Draws the hint of an empty workspace: a few lines in the middle of the view.

use super::Frame;
use super::bar::{plain, width, write};

/// Writes `lines` centred in `into`, without a box. Lines and rows that do not
/// fit are cut.
pub(super) fn draw_hint(lines: &[String], into: &mut Frame) {
    let (cols, rows) = (usize::from(into.size.cols), usize::from(into.size.rows));
    let top = rows.saturating_sub(lines.len()) / 2;
    if cols == 0 {
        return;
    }
    for (line, row) in lines.iter().zip(into.cells.chunks_mut(cols).skip(top)) {
        let span = [plain(line)];
        let left = cols.saturating_sub(width(&span)) / 2;
        write(&span, left, row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::Size;

    fn text(cols: u16, rows: u16) -> Vec<String> {
        let lines = ["Empty".to_string(), "c  open".to_string()];
        let mut frame = Frame::blank(Size { cols, rows });
        draw_hint(&lines, &mut frame);
        (0..usize::from(rows))
            .map(|row| {
                let cols = usize::from(cols);
                let cells = &frame.cells[row * cols..(row + 1) * cols];
                cells.iter().map(|cell| cell.ch).collect()
            })
            .collect()
    }

    #[test]
    fn centres_each_line() {
        assert_eq!(
            text(11, 4),
            ["           ", "   Empty   ", "  c  open  ", "           "]
        );
    }

    #[test]
    fn is_cut_to_the_view() {
        assert_eq!(text(4, 1), ["Empt"]);
        assert_eq!(text(0, 3), ["", "", ""]);
        assert_eq!(text(4, 0), [] as [&str; 0]);
    }
}

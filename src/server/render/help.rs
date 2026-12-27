//! Draws the help: the bound keys, in a box over the middle of the panes.

use super::Frame;
use super::bar::{colored, plain, width, write};
use super::compose::half;
use crate::server::core::HelpLine;
use crate::term::{Cell, CellWidth, Color};

/// Cells between the keys and what they do.
const GAP: usize = 2;
/// A border and a blank on each side of a row.
const EDGES: usize = 4;

/// Draws `lines` in a box in the middle of `into`, bordered in `accent`, and
/// hides the cursor. A box too big for the frame is cut, and ends in `…` if
/// lines are left out.
pub(super) fn draw_help(lines: &[HelpLine], accent: Color, into: &mut Frame) {
    into.cursor = None;
    let (cols, rows) = (usize::from(into.size.cols), usize::from(into.size.rows));
    let keys = lines.iter().filter_map(|line| match line {
        HelpLine::Keys { keys, .. } => Some(width(&[plain(keys)])),
        HelpLine::Heading { .. } => None,
    });
    let keys = keys.max().unwrap_or(0);
    let longest = lines.iter().map(|line| match line {
        HelpLine::Heading { name, what } => width(&[plain(name)]) + GAP + width(&[plain(what)]),
        HelpLine::Keys { what, .. } => keys + GAP + width(&[plain(what)]),
    });
    let wide = (longest.max().unwrap_or(0) + EDGES).min(cols);
    let high = (lines.len() + 2).min(rows);
    if wide < 2 || high < 2 {
        return;
    }
    let (left, top) = ((cols - wide) / 2, (rows - high) / 2);
    let (right, bottom) = (left + wide - 1, top + high - 1);
    let border = |ch| Cell {
        ch,
        fg: accent,
        ..Cell::default()
    };

    for y in top..=bottom {
        let row = &mut into.cells[y * cols..(y + 1) * cols];
        // Wide characters the box cuts in two.
        if left > 0 && row[left - 1].width == CellWidth::Wide {
            row[left - 1] = half(&row[left - 1]);
        }
        if right + 1 < cols && row[right + 1].width == CellWidth::Spacer {
            row[right + 1] = half(&row[right + 1]);
        }
        let (start, fill, end) = if y == top {
            ('┌', border('─'), '┐')
        } else if y == bottom {
            ('└', border('─'), '┘')
        } else {
            ('│', Cell::default(), '│')
        };
        row[left..=right].fill(fill);
        row[left] = border(start);
        row[right] = border(end);
    }

    // The text stops short of the right blank and border.
    let end = (left + wide).saturating_sub(2);
    let inner = high - 2;
    for (at, line) in lines.iter().take(inner).enumerate() {
        let y = top + 1 + at;
        let row = &mut into.cells[y * cols..y * cols + end];
        if at + 1 == inner && lines.len() > inner {
            write(&[plain("…")], left + 2, row);
        } else {
            match line {
                HelpLine::Heading { name, what } => {
                    let text = format!("{name}{:GAP$}{what}", "");
                    write(&[colored(&text, accent)], left + 2, row);
                }
                HelpLine::Keys { keys: bound, what } => {
                    write(&[plain(bound)], left + 2, row);
                    write(&[plain(what)], left + 2 + keys + GAP, row);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::{Cursor, Size};

    const ACCENT: Color = Color::Indexed(5);

    fn lines() -> Vec<HelpLine> {
        let keys = |keys: &str, what: &'static str| HelpLine::Keys {
            keys: keys.into(),
            what: what.into(),
        };
        vec![
            keys("c", "open"),
            keys("h left", "focus left"),
            keys("?", "help"),
        ]
    }

    /// The help drawn over a frame full of `x`.
    fn draw(cols: u16, rows: u16) -> Frame {
        let mut frame = Frame::blank(Size { cols, rows });
        frame.cells.iter_mut().for_each(|cell| cell.ch = 'x');
        frame.cursor = Some(Cursor { col: 0, row: 0 });
        draw_help(&lines(), ACCENT, &mut frame);
        assert_eq!(frame.cursor, None);
        frame
    }

    fn text(frame: &Frame) -> Vec<String> {
        frame
            .cells
            .chunks(frame.size.cols.into())
            .map(|row| row.iter().map(|cell| cell.ch).collect())
            .collect()
    }

    #[test]
    fn is_a_box_in_the_middle() {
        let frame = draw(26, 7);
        assert_eq!(
            text(&frame),
            [
                "xxxxxxxxxxxxxxxxxxxxxxxxxx",
                "xx┌────────────────────┐xx",
                "xx│ c       open       │xx",
                "xx│ h left  focus left │xx",
                "xx│ ?       help       │xx",
                "xx└────────────────────┘xx",
                "xxxxxxxxxxxxxxxxxxxxxxxxxx",
            ]
        );
        assert_eq!(frame.cells[26 + 2].fg, ACCENT);
        assert_eq!(frame.cells[2 * 26 + 4].fg, Color::Default);
    }

    #[test]
    fn draws_headings_in_the_accent() {
        let mut frame = Frame::blank(Size { cols: 26, rows: 4 });
        let heading = HelpLine::Heading {
            name: "Panes",
            what: "stacked in a column",
        };
        draw_help(&[heading], ACCENT, &mut frame);
        // The heading is cut like any other line.
        assert_eq!(text(&frame)[1], "│ Panes  stacked in a co │");
        assert_eq!(frame.cells[26 + 2].fg, ACCENT);
    }

    #[test]
    fn is_cut_to_a_small_frame() {
        assert_eq!(
            text(&draw(12, 4)),
            [
                "┌──────────┐",
                "│ c        │",
                "│ …        │",
                "└──────────┘",
            ]
        );
        assert_eq!(text(&draw(2, 2)), ["┌┐", "└┘"]);
        assert_eq!(text(&draw(1, 5)), ["x"; 5]);
        assert_eq!(text(&draw(5, 1)), ["xxxxx"]);
    }

    #[test]
    fn halves_the_wide_characters_it_cuts() {
        let mut frame = Frame::blank(Size { cols: 24, rows: 5 });
        // One across each side of the box, which is columns 1 to 22.
        for at in [0, 22] {
            frame.cells[at].ch = '漢';
            frame.cells[at].width = CellWidth::Wide;
            frame.cells[at + 1].width = CellWidth::Spacer;
        }
        draw_help(&lines(), ACCENT, &mut frame);
        for at in [0, 23] {
            assert_eq!(frame.cells[at].ch, ' ');
            assert_eq!(frame.cells[at].width, CellWidth::Narrow);
        }
    }
}

//! Draws the status bar: workspaces, columns and title on the left, and the
//! mode or how to get help on the right.

use unicode_width::UnicodeWidthChar;

use super::{Bar, BarMode, Frame};
use crate::term::{Cell, CellWidth, Color};

/// Cells between two groups.
const GAP: &str = "  ";

/// Text and its colour.
type Span = (String, Color);

/// Appends the bar to `into` as one more row; its active items are in `accent`.
/// A bar too wide for the frame goes without the title, then the columns, then
/// the right end, and is cut if it still does not fit.
pub(super) fn draw_bar(bar: &Bar, accent: Color, into: &mut Frame) {
    let cols = usize::from(into.size.cols);
    let start = into.cells.len();
    into.cells.resize(start + cols, Cell::default());
    into.size.rows += 1;
    let row = &mut into.cells[start..];

    let mut groups = [
        workspaces(bar, accent),
        columns(bar, accent),
        vec![plain(bar.title.as_deref().unwrap_or_default())],
    ];
    let mut right = right(bar, accent);
    let fits = |groups: &[Vec<Span>], right: &[Span]| {
        let right = match width(right) {
            0 => 0,
            right => GAP.len() + right,
        };
        width(&join(groups)) + right <= cols
    };
    for drop in [2, 1] {
        if !fits(&groups, &right) {
            groups[drop].clear();
        }
    }
    if !fits(&groups, &right) {
        right.clear();
    }
    write(&join(&groups), 0, row);
    write(&right, cols - width(&right).min(cols), row);
}

/// The workspaces by number, from 1.
fn workspaces(bar: &Bar, accent: Color) -> Vec<Span> {
    let mut spans = Vec::new();
    for index in 0..bar.workspaces {
        if index > 0 {
            spans.push(plain(" "));
        }
        let color = if index == bar.active {
            accent
        } else {
            Color::Default
        };
        spans.push(((index + 1).to_string(), color));
    }
    spans
}

/// The columns by number, from 1, with those in view between brackets.
fn columns(bar: &Bar, accent: Color) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut open = false;
    for (index, column) in bar.columns.iter().enumerate() {
        if open && !column.visible {
            spans.push(plain("]"));
            open = false;
        }
        if index > 0 {
            spans.push(plain(" "));
        }
        if !open && column.visible {
            spans.push(plain("["));
            open = true;
        }
        let color = if column.focused {
            accent
        } else {
            Color::Default
        };
        spans.push(((index + 1).to_string(), color));
    }
    if open {
        spans.push(plain("]"));
    }
    spans
}

/// The mode, or in none the keys for help.
fn right(bar: &Bar, accent: Color) -> Vec<Span> {
    let mode = |name: &str| (name.to_string(), accent);
    match bar.mode {
        BarMode::Normal => bar
            .help_key
            .iter()
            .map(|key| plain(&format!("{key} help")))
            .collect(),
        BarMode::Prefix => vec![mode("PREFIX")],
        BarMode::Repeat => vec![mode("REPEAT")],
        BarMode::Scroll => vec![mode("SCROLL"), plain("  y copy  q quit")],
    }
}

pub(super) fn plain(text: &str) -> Span {
    (text.to_string(), Color::Default)
}

/// The groups that have text, with a gap between them.
fn join(groups: &[Vec<Span>]) -> Vec<Span> {
    let mut spans = Vec::new();
    for group in groups.iter().filter(|group| width(group) > 0) {
        if !spans.is_empty() {
            spans.push(plain(GAP));
        }
        spans.extend_from_slice(group);
    }
    spans
}

pub(super) fn width(spans: &[Span]) -> usize {
    spans
        .iter()
        .flat_map(|(text, _)| text.chars())
        .filter_map(UnicodeWidthChar::width)
        .sum()
}

/// Writes `spans` into `row` from column `at`, as far as they fit.
pub(super) fn write(spans: &[Span], mut at: usize, row: &mut [Cell]) {
    // Where the last character went, for the marks that combine with it.
    let mut last = None;
    for (text, fg) in spans {
        for ch in text.chars() {
            // Control characters have no width and are left out.
            let Some(width) = ch.width() else {
                continue;
            };
            if width == 0 {
                if let Some(cell) = last.map(|last: usize| &mut row[last]) {
                    let mut marks = cell.zerowidth.take().map(Vec::from).unwrap_or_default();
                    marks.push(ch);
                    cell.zerowidth = Some(marks.into());
                }
                continue;
            }
            if at + width > row.len() {
                return;
            }
            row[at] = Cell {
                ch,
                fg: *fg,
                width: if width == 2 {
                    CellWidth::Wide
                } else {
                    CellWidth::Narrow
                },
                ..Cell::default()
            };
            if width == 2 {
                row[at + 1] = Cell {
                    fg: *fg,
                    width: CellWidth::Spacer,
                    ..Cell::default()
                };
            }
            last = Some(at);
            at += width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::ColumnMark;
    use crate::term::Size;

    const ACCENT: Color = Color::Indexed(5);

    /// Two workspaces and four columns, the middle two in view.
    fn bar() -> Bar {
        let column = |focused, visible| ColumnMark { focused, visible };
        Bar {
            workspaces: 2,
            active: 1,
            columns: vec![
                column(false, false),
                column(false, true),
                column(true, true),
                column(false, false),
            ],
            title: Some("vim".into()),
            mode: BarMode::Normal,
            help_key: Some("ctrl-b ?".into()),
        }
    }

    /// The bar's row below one blank row.
    fn draw(bar: &Bar, cols: u16) -> Frame {
        let mut frame = Frame::blank(Size { cols, rows: 1 });
        draw_bar(bar, ACCENT, &mut frame);
        assert_eq!(frame.size, Size { cols, rows: 2 });
        assert_eq!(frame.cells.len(), 2 * usize::from(cols));
        frame.cells.drain(..usize::from(cols));
        frame
    }

    fn text(bar: &Bar, cols: u16) -> String {
        draw(bar, cols)
            .cells
            .iter()
            .filter(|cell| cell.width != CellWidth::Spacer)
            .map(|cell| cell.ch)
            .collect()
    }

    #[test]
    fn lists_workspaces_columns_title_and_help() {
        assert_eq!(text(&bar(), 40), "1 2  1 [2 3] 4  vim        ctrl-b ? help");
        let frame = draw(&bar(), 40);
        let accented: String = frame
            .cells
            .iter()
            .filter(|cell| cell.fg == ACCENT)
            .map(|cell| cell.ch)
            .collect();
        assert_eq!(accented, "23");
    }

    #[test]
    fn names_the_mode() {
        for (mode, right) in [
            (BarMode::Prefix, "PREFIX"),
            (BarMode::Repeat, "REPEAT"),
            (BarMode::Scroll, "SCROLL  y copy  q quit"),
        ] {
            let got = text(&Bar { mode, ..bar() }, 60);
            assert!(got.ends_with(&format!("  {right}")), "{got}");
        }
        let unbound = Bar {
            help_key: None,
            ..bar()
        };
        assert_eq!(text(&unbound, 20), "1 2  1 [2 3] 4  vim ");
    }

    #[test]
    fn a_narrow_bar_drops_the_title_then_columns_then_the_right_end() {
        assert_eq!(text(&bar(), 34), "1 2  1 [2 3] 4  vim  ctrl-b ? help");
        assert_eq!(text(&bar(), 33), "1 2  1 [2 3] 4      ctrl-b ? help");
        assert_eq!(text(&bar(), 28), "1 2            ctrl-b ? help");
        assert_eq!(text(&bar(), 17), "1 2              ");
        assert_eq!(text(&bar(), 2), "1 ");
        assert_eq!(text(&bar(), 0), "");
    }

    #[test]
    fn wide_and_combining_characters_take_their_cells() {
        let titled = Bar {
            workspaces: 1,
            active: 0,
            columns: Vec::new(),
            title: Some("漢e\u{301}".into()),
            mode: BarMode::Normal,
            help_key: None,
        };
        let frame = draw(&titled, 8);
        assert_eq!(text(&titled, 8), "1  漢e  ");
        assert_eq!(frame.cells[3].width, CellWidth::Wide);
        assert_eq!(frame.cells[4].width, CellWidth::Spacer);
        assert_eq!(frame.cells[5].zerowidth.as_deref(), Some(&['\u{301}'][..]));
    }
}

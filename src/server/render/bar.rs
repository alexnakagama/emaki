//! Draws the status bar: workspaces and named columns on the left, and the mode
//! or how to get help on the right. After the prefix, key hints take the row.

use unicode_width::UnicodeWidthChar;

use super::{Bar, BarMode, Frame};
use crate::server::core::KeyHint;
use crate::term::{Cell, CellWidth, Color};

/// Cells between the two ends.
const GAP: &str = "  ";

/// What goes before each column.
const DIVIDER: &str = " │ ";

/// The colour of a column out of view.
const HIDDEN: Color = Color::Indexed(8);

/// Text and its colour.
type Span = (String, Color);

/// How much the left end says of the columns.
#[derive(Clone, Copy)]
enum Columns {
    /// Numbers, and names of at most this many cells.
    Named(usize),
    Numbered,
    Left,
}

/// The left ends from the fullest to the barest: whether the workspaces are
/// called so, and what is said of the columns.
const LEFT: [(bool, Columns); 5] = [
    (true, Columns::Named(24)),
    (true, Columns::Named(12)),
    (true, Columns::Numbered),
    (true, Columns::Left),
    (false, Columns::Left),
];

/// Appends the bar to `into` as one more row; its active items are in `accent`.
/// After the prefix it holds the hints. Otherwise, a bar too wide for the frame says less on the left, then goes without the
/// right end, and is cut if it still does not fit.
pub(super) fn draw_bar(bar: &Bar, accent: Color, into: &mut Frame) {
    let cols = usize::from(into.size.cols);
    let start = into.cells.len();
    into.cells.resize(start + cols, Cell::default());
    into.size.rows += 1;
    let row = &mut into.cells[start..];

    if bar.mode == BarMode::Prefix {
        write(&hints(&bar.hints, accent, cols), 0, row);
        return;
    }
    let mut right = right(bar, accent);
    let end = match width(&right) {
        0 => 0,
        end => GAP.len() + end,
    };
    let mut left = Vec::new();
    for (word, names) in LEFT {
        left = workspaces(bar, word, accent);
        left.extend(columns(bar, names, accent));
        if width(&left) + end <= cols {
            break;
        }
    }
    if width(&left) + end > cols {
        right.clear();
    }
    write(&left, 0, row);
    write(&right, cols - width(&right).min(cols), row);
}

/// `PREFIX` and as many hints as fit in `cols` cells. They are left out from
/// the end, except that the last one, how to see all keys, goes last.
fn hints(hints: &[KeyHint], accent: Color, cols: usize) -> Vec<Span> {
    let label = ("PREFIX".to_string(), accent);
    let Some((last, others)) = hints.split_last() else {
        return vec![label];
    };
    let row = |others: &[KeyHint]| {
        let mut spans = vec![label.clone()];
        for hint in others.iter().chain([last]) {
            spans.push(plain(GAP));
            spans.push((hint.keys.clone(), accent));
            spans.push(plain(&format!(" {}", hint.what)));
        }
        spans
    };
    (0..=others.len())
        .rev()
        .map(|kept| row(&others[..kept]))
        .find(|spans| width(spans) <= cols)
        .unwrap_or_else(|| vec![label.clone()])
}

/// The workspaces by number, from 1. With `word`, they are called so and the
/// active one is between brackets.
fn workspaces(bar: &Bar, word: bool, accent: Color) -> Vec<Span> {
    let mut spans = Vec::new();
    if word {
        spans.push(plain("Workspace "));
    }
    for index in 0..bar.workspaces {
        if index > 0 {
            spans.push(plain(" "));
        }
        let number = index + 1;
        spans.push(match index == bar.active {
            true if word => (format!("[{number}]"), accent),
            true => (number.to_string(), accent),
            false => plain(&number.to_string()),
        });
    }
    spans
}

/// The columns by number, from 1, each marked on the side it is hidden on.
fn columns(bar: &Bar, names: Columns, accent: Color) -> Vec<Span> {
    let limit = match names {
        Columns::Named(limit) => Some(limit),
        Columns::Numbered => None,
        Columns::Left => return Vec::new(),
    };
    // The focused column is in view, so hidden ones are to one side of it.
    let focused = bar.columns.iter().position(|column| column.focused);
    let mut spans = Vec::new();
    for (index, column) in bar.columns.iter().enumerate() {
        let mut label = (index + 1).to_string();
        if let Some(limit) = limit {
            label.push(' ');
            label.push_str(&cut(&column.name, limit));
        }
        spans.push(plain(DIVIDER));
        spans.push(if column.visible {
            let color = if column.focused {
                accent
            } else {
                Color::Default
            };
            (label, color)
        } else if focused.is_some_and(|focused| index < focused) {
            (format!("‹ {label}"), HIDDEN)
        } else {
            (format!("{label} ›"), HIDDEN)
        });
    }
    spans
}

/// `name` in at most `limit` cells, ending in `…` if any of it is left out.
fn cut(name: &str, limit: usize) -> String {
    let widths = name.chars().filter_map(UnicodeWidthChar::width);
    if widths.sum::<usize>() <= limit {
        return name.to_string();
    }
    let mut used = 1;
    let mut kept: String = name
        .chars()
        .take_while(|ch| {
            used += ch.width().unwrap_or(0);
            used <= limit
        })
        .collect();
    kept.push('…');
    kept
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
        // The hints take the whole row.
        BarMode::Prefix => Vec::new(),
        BarMode::Repeat => vec![mode("REPEAT"), plain("  no prefix needed")],
        BarMode::Scroll => vec![
            mode("SCROLL"),
            plain("  v select  / search  y copy  q quit"),
        ],
    }
}

pub(super) fn plain(text: &str) -> Span {
    (text.to_string(), Color::Default)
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
    use crate::server::core::Bindings;
    use crate::server::render::BarColumn;
    use crate::term::Size;

    const ACCENT: Color = Color::Indexed(5);

    fn column(name: &str, focused: bool, visible: bool) -> BarColumn {
        BarColumn {
            name: name.into(),
            focused,
            visible,
        }
    }

    /// Two workspaces and four columns, the middle two in view.
    fn bar() -> Bar {
        Bar {
            workspaces: 2,
            active: 0,
            columns: vec![
                column("sh", false, false),
                column("nvim", false, true),
                column("cargo test", true, true),
                column("top", false, false),
            ],
            hints: Vec::new(),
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

    /// The characters of the row in `color`.
    fn coloured(frame: &Frame, color: Color) -> String {
        let cells = frame.cells.iter().filter(|cell| cell.fg == color);
        cells.map(|cell| cell.ch).collect()
    }

    #[test]
    fn names_the_workspaces_the_columns_and_the_help() {
        assert_eq!(
            text(&bar(), 80),
            "Workspace [1] 2 │ ‹ 1 sh │ 2 nvim │ 3 cargo test │ 4 top ›         ctrl-b ? help"
        );
        let frame = draw(&bar(), 80);
        assert_eq!(coloured(&frame, ACCENT), "[1]3 cargo test");
        assert_eq!(coloured(&frame, HIDDEN), "‹ 1 sh4 top ›");
    }

    #[test]
    fn names_the_mode() {
        for (mode, right) in [
            (BarMode::Repeat, "REPEAT  no prefix needed"),
            (
                BarMode::Scroll,
                "SCROLL  v select  / search  y copy  q quit",
            ),
        ] {
            let got = text(&Bar { mode, ..bar() }, 100);
            assert!(got.ends_with(&format!("  {right}")), "{got}");
        }
        let unbound = Bar {
            help_key: None,
            columns: Vec::new(),
            ..bar()
        };
        assert_eq!(text(&unbound, 20), "Workspace [1] 2     ");
    }

    #[test]
    fn the_prefix_fills_the_row_with_hints() {
        let prefix = Bar {
            mode: BarMode::Prefix,
            hints: Bindings::default().hints(),
            ..bar()
        };
        let got = text(&prefix, 80);
        assert_eq!(
            got.trim_end(),
            "PREFIX  c new  v split  x close  h j k l focus  r width  [ scroll  ? all keys"
        );
        let frame = draw(&prefix, 80);
        assert_eq!(coloured(&frame, ACCENT), "PREFIXcvxh j k lr[?");

        let at = |cols| text(&prefix, cols).trim_end().to_string();
        assert_eq!(at(37), "PREFIX  c new  v split  ? all keys");
        assert_eq!(at(20), "PREFIX  ? all keys");
        assert_eq!(at(17), "PREFIX");
        assert_eq!(at(3), "PRE");
        assert_eq!(at(0), "");

        let unbound = Bar {
            hints: Vec::new(),
            ..prefix
        };
        assert_eq!(text(&unbound, 8), "PREFIX  ");
    }

    #[test]
    fn long_names_are_cut() {
        assert_eq!(cut("abcd", 4), "abcd");
        assert_eq!(cut("abcde", 4), "abc…");
        assert_eq!(cut("漢漢漢", 4), "漢…");
        assert_eq!(cut("abe\u{301}fg", 4), "abe\u{301}…");

        let long = Bar {
            workspaces: 1,
            columns: vec![column(&"x".repeat(30), true, true)],
            help_key: None,
            ..bar()
        };
        let got = text(&long, 60);
        assert_eq!(
            got.trim_end(),
            format!("Workspace [1] │ 1 {}…", "x".repeat(23))
        );
        let got = text(&long, 40);
        assert_eq!(
            got.trim_end(),
            format!("Workspace [1] │ 1 {}…", "x".repeat(11))
        );
    }

    #[test]
    fn a_narrow_bar_says_less_and_then_drops_the_right_end() {
        let at = |cols| text(&bar(), cols);
        assert_eq!(
            at(73),
            "Workspace [1] 2 │ ‹ 1 sh │ 2 nvim │ 3 cargo test │ 4 top ›  ctrl-b ? help"
        );
        // These names are under twelve cells, so they go all at once.
        assert_eq!(
            at(72),
            "Workspace [1] 2 │ ‹ 1 │ 2 │ 3 │ 4 ›                        ctrl-b ? help"
        );
        assert_eq!(at(50), "Workspace [1] 2 │ ‹ 1 │ 2 │ 3 │ 4 ›  ctrl-b ? help");
        assert_eq!(at(49), "Workspace [1] 2                     ctrl-b ? help");
        assert_eq!(at(30), "Workspace [1] 2  ctrl-b ? help");
        assert_eq!(at(29), "1 2             ctrl-b ? help");
        assert_eq!(at(17), "1 2              ");
        assert_eq!(at(2), "1 ");
        assert_eq!(at(0), "");
    }

    #[test]
    fn wide_and_combining_characters_take_their_cells() {
        let wide = Bar {
            workspaces: 1,
            columns: vec![column("漢e\u{301}", true, true)],
            help_key: None,
            ..bar()
        };
        let frame = draw(&wide, 22);
        assert_eq!(text(&wide, 22), "Workspace [1] │ 1 漢e ");
        assert_eq!(frame.cells[18].width, CellWidth::Wide);
        assert_eq!(frame.cells[19].width, CellWidth::Spacer);
        assert_eq!(frame.cells[20].zerowidth.as_deref(), Some(&['\u{301}'][..]));
    }
}

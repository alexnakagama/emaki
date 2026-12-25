//! Draws a scene's panes, separators, dividers, hint, help,
//! status bar and search prompt into a frame.

use std::ops::Range;

use super::bar::draw_bar;
use super::help::draw_help;
use super::hint::draw_hint;
use super::prompt::draw_prompt;
use super::{Frame, Scene};
use crate::layout::{Divider, PaneId, Placement};
use crate::term::{Cell, CellWidth, Color, Cursor, ScrollPosition, Snapshot};

const SEPARATOR: char = '│';
const DIVIDER: char = '─';
const UNFOCUSED: Color = Color::Indexed(8);

/// Draws `scene` into `into`, reusing its buffers. A pane without a snapshot is
/// blank, as is any part of a placement its snapshot does not reach. Panes
/// without the focus are dimmed; `accent` marks what has it.
pub fn compose<'a>(
    scene: &Scene,
    snapshot: impl Fn(PaneId) -> Option<&'a Snapshot>,
    accent: Color,
    into: &mut Frame,
) {
    into.size = scene.view;
    into.cursor = None;
    into.cells.clear();
    let len = usize::from(scene.view.cols) * usize::from(scene.view.rows);
    into.cells.resize(len, Cell::default());

    for placement in &scene.panes {
        if let Some(snapshot) = snapshot(placement.pane) {
            draw_pane(placement, snapshot, accent, into);
        }
    }
    draw_separators(scene, accent, into);
    draw_dividers(scene, accent, into);
    draw_hint(&scene.hint, into);
    if let Some(help) = &scene.help {
        draw_help(help, accent, into);
    }
    // Last: it is a row below the view.
    if let Some(bar) = &scene.bar {
        draw_bar(bar, accent, into);
    }
    // Over the bar, or over the panes' last row without one.
    if let Some(query) = &scene.prompt {
        draw_prompt(query, accent, into);
    }
}

fn draw_pane(placement: &Placement, snapshot: &Snapshot, accent: Color, into: &mut Frame) {
    let (x, y) = (i64::from(placement.x), i64::from(placement.y));
    let width = usize::from(into.size.cols);
    // The pane columns and rows that the placement, snapshot and view share.
    let cols = clip(x, placement.cols.min(snapshot.size.cols), into.size.cols);
    let rows = clip(y, placement.rows.min(snapshot.size.rows), into.size.rows);

    for row in rows.clone() {
        for col in cols.clone() {
            let from = row * usize::from(snapshot.size.cols) + col;
            let Some(cell) = snapshot.cells.get(from) else {
                continue;
            };
            // Clipping cuts wide characters, and so does a program that erases
            // one of their columns.
            let is = |at: usize, width| snapshot.cells.get(at).is_some_and(|c| c.width == width);
            let halved = match cell.width {
                CellWidth::Narrow => false,
                CellWidth::Wide => col + 1 == cols.end || !is(from + 1, CellWidth::Spacer),
                CellWidth::Spacer => col == cols.start || !is(from - 1, CellWidth::Wide),
            };
            // `row` is in `rows` and `col` in `cols`, so both are in the view.
            let to = (y + row as i64) as usize * width + (x + col as i64) as usize;
            let mut cell = if halved { half(cell) } else { cell.clone() };
            cell.attrs.dim |= !placement.focused;
            into.cells[to] = cell;
        }
    }

    if let Some(position) = snapshot.scroll
        && rows.contains(&0)
    {
        draw_position(placement, position, cols.clone(), accent, into);
    }

    if placement.focused {
        into.cursor = snapshot
            .cursor
            .filter(|cursor| {
                cols.contains(&usize::from(cursor.col)) && rows.contains(&usize::from(cursor.row))
            })
            .map(|cursor| Cursor {
                col: (x + i64::from(cursor.col)) as u16,
                row: (y + i64::from(cursor.row)) as u16,
            });
    }
}

/// Writes `[offset/history]`, with `no match` before it after a failed search,
/// over the right end of the pane's first row, which
/// is in view, as are its columns `cols`. Nothing is written if it does not fit.
fn draw_position(
    placement: &Placement,
    position: ScrollPosition,
    cols: Range<usize>,
    accent: Color,
    into: &mut Frame,
) {
    let mut label = format!("[{}/{}]", position.offset, position.history);
    if position.missed {
        let missed = format!("no match {label}");
        if missed.len() <= cols.len() {
            label = missed;
        }
    }
    // ASCII, so a byte is a column.
    if label.len() > cols.len() {
        return;
    }
    let width = usize::from(into.size.cols);
    let (x, y) = (i64::from(placement.x), i64::from(placement.y));
    let row = y as usize * width;
    // `col` is in `cols`, so it is in the view.
    let at = |col: usize| row + (x + col as i64) as usize;
    let start = cols.end - label.len();
    if start > cols.start {
        let before = &mut into.cells[at(start - 1)];
        if before.width == CellWidth::Wide {
            *before = half(before);
        }
    }
    for (col, ch) in (start..).zip(label.chars()) {
        let mut cell = line(ch, Some(accent));
        cell.attrs.dim = !placement.focused;
        into.cells[at(col)] = cell;
    }
}

/// The part of `0..len`, placed at `x`, that lies within `0..view`.
fn clip(x: i64, len: u16, view: u16) -> Range<usize> {
    let len = i64::from(len);
    let start = (-x).clamp(0, len);
    let end = (i64::from(view) - x).clamp(start, len);
    // Both are within `0..=len`.
    start as usize..end as usize
}

/// What is left of a wide character cut in two: a space in the same style.
pub(super) fn half(cell: &Cell) -> Cell {
    Cell {
        ch: ' ',
        zerowidth: None,
        width: CellWidth::Narrow,
        ..*cell
    }
}

fn draw_separators(scene: &Scene, accent: Color, into: &mut Frame) {
    let focused = scene.panes.iter().find(|placement| placement.focused);
    let width = usize::from(into.size.cols);
    let view = into.size.cols;
    let in_view = |&col: &i32| u16::try_from(col).ok().filter(|&col| col < view);
    for col in scene.separators.iter().filter_map(in_view) {
        let beside_focus = focused.filter(|pane| {
            let (col, x) = (i64::from(col), i64::from(pane.x));
            col == x - 1 || col == x + i64::from(pane.cols)
        });
        for row in 0..into.size.rows {
            // In the accent only along the focused pane's own rows.
            let beside_focus = beside_focus.is_some_and(|pane| {
                let (row, y) = (i64::from(row), i64::from(pane.y));
                (y..y + i64::from(pane.rows)).contains(&row)
            });
            into.cells[usize::from(row) * width + usize::from(col)] =
                line(SEPARATOR, beside_focus.then_some(accent));
        }
    }
}

fn draw_dividers(scene: &Scene, accent: Color, into: &mut Frame) {
    let focused = scene.panes.iter().find(|placement| placement.focused);
    let width = usize::from(into.size.cols);
    for &Divider { x, y, cols } in scene.dividers.iter().filter(|d| d.y < into.size.rows) {
        let beside_focus = focused.is_some_and(|pane| {
            let (row, top) = (i64::from(y), i64::from(pane.y));
            pane.x == x && (row == top - 1 || row == top + i64::from(pane.rows))
        });
        let x = i64::from(x);
        for col in clip(x, cols, into.size.cols) {
            // `col` is in the clipped range, so `x + col` is in the view.
            let to = usize::from(y) * width + (x + col as i64) as usize;
            into.cells[to] = line(DIVIDER, beside_focus.then_some(accent));
        }
    }
}

/// A cell of a separator, divider or position label, in the accent if it has one.
fn line(ch: char, accent: Option<Color>) -> Cell {
    Cell {
        ch,
        fg: accent.unwrap_or(UNFOCUSED),
        ..Cell::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::core::HelpLine;
    use crate::server::render::{Bar, BarMode};
    use crate::term::Size;

    const PANE: PaneId = PaneId(1);
    const RED: Color = Color::Indexed(1);
    const ACCENT: Color = Color::Indexed(5);

    /// A snapshot of `rows`, where `漢` takes two columns and every cell has a
    /// red background.
    fn snapshot(rows: &[&str]) -> Snapshot {
        let mut cells = Vec::new();
        for row in rows {
            for ch in row.chars() {
                let cell = Cell {
                    ch,
                    bg: RED,
                    ..Cell::default()
                };
                if ch == '漢' {
                    cells.push(Cell {
                        width: CellWidth::Wide,
                        ..cell.clone()
                    });
                    cells.push(Cell {
                        ch: ' ',
                        width: CellWidth::Spacer,
                        ..cell
                    });
                } else {
                    cells.push(cell);
                }
            }
        }
        Snapshot {
            size: Size {
                cols: (cells.len() / rows.len()) as u16,
                rows: rows.len() as u16,
            },
            cells,
            cursor: Some(Cursor { col: 0, row: 0 }),
            ..Snapshot::default()
        }
    }

    fn placement(x: i32, cols: u16, rows: u16) -> Placement {
        Placement {
            pane: PANE,
            x,
            y: 0,
            cols,
            rows,
            focused: true,
        }
    }

    fn draw(cols: u16, rows: u16, placement: Placement, snapshot: &Snapshot) -> Frame {
        let scene = Scene {
            view: Size { cols, rows },
            panes: vec![placement],
            ..Scene::default()
        };
        let mut frame = Frame::default();
        compose(&scene, |_| Some(snapshot), ACCENT, &mut frame);
        frame
    }

    /// The rows as text, spacers removed.
    fn text(frame: &Frame) -> Vec<String> {
        frame
            .cells
            .chunks(frame.size.cols.into())
            .map(|row| {
                row.iter()
                    .filter(|cell| cell.width != CellWidth::Spacer)
                    .map(|cell| cell.ch)
                    .collect()
            })
            .collect()
    }

    #[test]
    fn copies_a_pane_and_its_cursor() {
        let got = draw(5, 2, placement(1, 3, 2), &snapshot(&["abc", "def"]));
        assert_eq!(text(&got), [" abc ", " def "]);
        assert_eq!(got.cursor, Some(Cursor { col: 1, row: 0 }));
    }

    #[test]
    fn clips_at_both_edges() {
        let mut shot = snapshot(&["abcdef"]);
        let left = draw(4, 1, placement(-2, 6, 1), &shot);
        assert_eq!(text(&left), ["cdef"]);
        assert_eq!(left.cursor, None);
        shot.cursor = Some(Cursor { col: 3, row: 0 });
        let right = draw(4, 1, placement(2, 6, 1), &shot);
        assert_eq!(text(&right), ["  ab"]);
        assert_eq!(right.cursor, None);
        let inside = draw(4, 1, placement(-2, 6, 1), &shot);
        assert_eq!(inside.cursor, Some(Cursor { col: 1, row: 0 }));
    }

    #[test]
    fn a_placement_outside_the_view_draws_nothing() {
        let shot = snapshot(&["abc"]);
        for x in [-3, 4, i32::MIN, i32::MAX] {
            let got = draw(4, 1, placement(x, 3, 1), &shot);
            assert_eq!(got.cells, Frame::blank(got.size).cells, "at {x}");
            assert_eq!(got.cursor, None);
        }
    }

    #[test]
    fn a_wide_character_cut_on_the_left_leaves_a_styled_space() {
        let got = draw(3, 1, placement(-1, 4, 1), &snapshot(&["漢ab"]));
        assert_eq!(text(&got), [" ab"]);
        assert_eq!(
            (got.cells[0].bg, got.cells[0].width),
            (RED, CellWidth::Narrow)
        );
    }

    #[test]
    fn a_wide_character_cut_on_the_right_leaves_a_styled_space() {
        let shot = snapshot(&["ab漢"]);
        // Cut by the view, then by the placement.
        for got in [
            draw(3, 1, placement(0, 4, 1), &shot),
            draw(4, 1, placement(0, 3, 1), &shot),
        ] {
            assert_eq!(got.cells[2].ch, ' ');
            assert_eq!(
                (got.cells[2].bg, got.cells[2].width),
                (RED, CellWidth::Narrow)
            );
        }
    }

    #[test]
    fn half_a_wide_character_in_a_snapshot_is_a_space() {
        // Without its spacer, then without its lead.
        for (gone, left) in [(1, 0), (0, 1)] {
            let mut shot = snapshot(&["漢"]);
            shot.cells[gone] = Cell::default();
            let got = draw(2, 1, placement(0, 2, 1), &shot);
            assert_eq!(got.cells[left].ch, ' ');
            assert_eq!(got.cells[left].width, CellWidth::Narrow);
            assert_eq!(got.cells[left].bg, RED);
        }
    }

    #[test]
    fn a_whole_wide_character_is_kept() {
        let got = draw(2, 1, placement(0, 2, 1), &snapshot(&["漢"]));
        assert_eq!(got.cells[0].width, CellWidth::Wide);
        assert_eq!(got.cells[1].width, CellWidth::Spacer);
    }

    #[test]
    fn a_smaller_snapshot_leaves_the_rest_blank() {
        let got = draw(4, 2, placement(0, 4, 2), &snapshot(&["ab"]));
        assert_eq!(text(&got), ["ab  ", "    "]);
        assert_eq!(got.cells[2], Cell::default());
    }

    #[test]
    fn a_larger_snapshot_is_cut_to_the_placement() {
        let mut shot = snapshot(&["abc", "def"]);
        shot.cursor = Some(Cursor { col: 0, row: 1 });
        let got = draw(4, 2, placement(0, 2, 1), &shot);
        assert_eq!(text(&got), ["ab  ", "    "]);
        assert_eq!(got.cursor, None);
    }

    #[test]
    fn a_missing_snapshot_is_blank_and_old_content_is_cleared() {
        let mut frame = draw(3, 1, placement(0, 3, 1), &snapshot(&["abc"]));
        let scene = Scene {
            view: frame.size,
            panes: vec![placement(0, 3, 1)],
            ..Scene::default()
        };
        compose(&scene, |_| None, ACCENT, &mut frame);
        assert_eq!(frame, Frame::blank(scene.view));
    }

    #[test]
    fn only_the_focused_pane_gives_the_cursor() {
        let unfocused = Placement {
            focused: false,
            ..placement(0, 1, 1)
        };
        assert_eq!(draw(1, 1, unfocused, &snapshot(&["a"])).cursor, None);
    }

    #[test]
    fn the_bar_is_a_row_below_the_view() {
        let scene = Scene {
            view: Size { cols: 3, rows: 1 },
            panes: vec![placement(0, 3, 1)],
            bar: Some(Bar {
                workspaces: 1,
                active: 0,
                columns: Vec::new(),
                hints: Vec::new(),
                mode: BarMode::Normal,
                help_key: None,
            }),
            ..Scene::default()
        };
        let shot = snapshot(&["abc"]);
        let mut frame = Frame::default();
        compose(&scene, |_| Some(&shot), ACCENT, &mut frame);
        assert_eq!(frame.size, Size { cols: 3, rows: 2 });
        assert_eq!(text(&frame), ["abc", "1  "]);
        assert_eq!(frame.cursor, Some(Cursor { col: 0, row: 0 }));
    }

    #[test]
    fn the_hint_is_over_the_strip_and_under_the_help() {
        let scene = Scene {
            view: Size { cols: 9, rows: 3 },
            hint: vec!["Empty".into()],
            ..Scene::default()
        };
        let mut frame = Frame::default();
        compose(&scene, |_| None, ACCENT, &mut frame);
        assert_eq!(text(&frame), ["         ", "  Empty  ", "         "]);

        let helped = Scene {
            help: Some(vec![HelpLine::Keys {
                keys: "c".into(),
                what: "open",
            }]),
            ..scene
        };
        compose(&helped, |_| None, ACCENT, &mut frame);
        assert!(text(&frame)[1].starts_with('│'), "{:?}", text(&frame));
    }

    #[test]
    fn an_unfocused_pane_is_dimmed() {
        let shot = snapshot(&["ab漢"]);
        let unfocused = Placement {
            focused: false,
            ..placement(0, 3, 1)
        };
        // The wide character is cut in half.
        let got = draw(3, 1, unfocused, &shot);
        assert!(got.cells.iter().all(|c| c.attrs.dim && c.bg == RED));
        let kept = draw(3, 1, placement(0, 3, 1), &shot);
        assert!(kept.cells.iter().all(|c| !c.attrs.dim));
    }

    #[test]
    fn separators_beside_the_focused_pane_take_the_accent() {
        let scene = Scene {
            view: Size { cols: 8, rows: 2 },
            panes: vec![placement(2, 2, 2)],
            // The outer two are beyond the view.
            separators: vec![-1, 1, 4, 7, 8],
            ..Scene::default()
        };
        let mut frame = Frame::default();
        compose(&scene, |_| None, ACCENT, &mut frame);
        assert_eq!(text(&frame), [" │  │  │", " │  │  │"]);
        let colors = [1, 4, 7].map(|col| frame.cells[col].fg);
        assert_eq!(colors, [ACCENT, ACCENT, UNFOCUSED]);
    }

    #[test]
    fn a_lower_pane_is_offset_and_clipped() {
        let mut shot = snapshot(&["ab", "cd", "ef"]);
        shot.cursor = Some(Cursor { col: 1, row: 1 });
        let at = |y| Placement {
            y,
            ..placement(0, 2, 3)
        };
        let below = draw(2, 3, at(1), &shot);
        assert_eq!(text(&below), ["  ", "ab", "cd"]);
        assert_eq!(below.cursor, Some(Cursor { col: 1, row: 2 }));
        let above = draw(2, 3, at(-1), &shot);
        assert_eq!(text(&above), ["cd", "ef", "  "]);
        assert_eq!(above.cursor, Some(Cursor { col: 1, row: 0 }));
        let gone = draw(2, 3, at(-2), &shot);
        assert_eq!(text(&gone), ["ef", "  ", "  "]);
        assert_eq!(gone.cursor, None);
        for y in [-3, 3, i32::MIN, i32::MAX] {
            assert_eq!(
                draw(2, 3, at(y), &shot),
                Frame::blank(Size { cols: 2, rows: 3 })
            );
        }
    }

    #[test]
    fn only_the_focused_panes_edges_take_the_accent() {
        // Three panes of one row in the left column, the middle one focused,
        // and a second column of the same stack beside it.
        let focused = Placement {
            y: 2,
            ..placement(0, 2, 1)
        };
        let divider = |x, y| Divider { x, y, cols: 2 };
        let scene = Scene {
            view: Size { cols: 5, rows: 7 },
            panes: vec![focused],
            separators: vec![2],
            dividers: vec![divider(0, 1), divider(0, 3), divider(0, 5), divider(3, 1)],
            ..Scene::default()
        };
        let mut frame = Frame::default();
        compose(&scene, |_| None, ACCENT, &mut frame);
        assert_eq!(
            text(&frame),
            [
                "  │  ",
                "──│──",
                "  │  ",
                "──│  ",
                "  │  ",
                "──│  ",
                "  │  "
            ]
        );
        let accented: Vec<_> = (0..frame.cells.len())
            .filter(|&at| frame.cells[at].fg == ACCENT)
            .map(|at| (at % 5, at / 5))
            .collect();
        assert_eq!(accented, [(0, 1), (1, 1), (2, 2), (0, 3), (1, 3)]);
    }

    /// `snapshot` of `rows`, scrolled 2 of 10 lines up.
    fn scrolled(rows: &[&str]) -> Snapshot {
        Snapshot {
            scroll: Some(ScrollPosition {
                offset: 2,
                history: 10,
                missed: false,
            }),
            ..snapshot(rows)
        }
    }

    #[test]
    fn the_position_is_on_the_right_of_the_first_row() {
        let shot = scrolled(&["abcdefgh", "ijklmnop"]);
        let got = draw(8, 2, placement(0, 8, 2), &shot);
        assert_eq!(text(&got), ["ab[2/10]", "ijklmnop"]);
        assert_eq!((got.cells[2].fg, got.cells[2].bg), (ACCENT, Color::Default));
        // Within the visible columns, clipped on either side.
        let right = draw(8, 2, placement(1, 8, 2), &shot);
        assert_eq!(text(&right), [" a[2/10]", " ijklmno"]);
        let left = draw(8, 2, placement(-1, 8, 2), &shot);
        assert_eq!(text(&left), ["b[2/10] ", "jklmnop "]);
    }

    #[test]
    fn the_position_says_that_a_search_failed() {
        let mut shot = scrolled(&["abcdefghijklmnop"]);
        shot.scroll.as_mut().unwrap().missed = true;
        let got = draw(16, 1, placement(0, 16, 1), &shot);
        assert_eq!(text(&got), ["ano match [2/10]"]);
        let narrow = draw(14, 1, placement(0, 14, 1), &shot);
        assert_eq!(text(&narrow), ["abcdefgh[2/10]"]);
    }

    #[test]
    fn the_position_is_left_out_when_it_cannot_be_shown() {
        let shot = scrolled(&["abcdefgh", "ijklmnop"]);
        let exact = draw(6, 1, placement(0, 6, 1), &shot);
        assert_eq!(text(&exact), ["[2/10]"]);
        let narrow = draw(5, 1, placement(0, 5, 1), &shot);
        assert_eq!(text(&narrow), ["abcde"]);
        let above = Placement {
            y: -1,
            ..placement(0, 8, 2)
        };
        assert_eq!(text(&draw(8, 1, above, &shot)), ["ijklmnop"]);
    }

    #[test]
    fn a_wide_character_cut_by_the_position_leaves_a_styled_space() {
        let shot = scrolled(&["a漢cdefg"]);
        let got = draw(8, 1, placement(0, 8, 1), &shot);
        assert_eq!(text(&got), ["a [2/10]"]);
        assert_eq!(
            (got.cells[1].bg, got.cells[1].width),
            (RED, CellWidth::Narrow)
        );
    }

    #[test]
    fn dividers_are_clipped() {
        let scene = Scene {
            view: Size { cols: 4, rows: 3 },
            dividers: vec![
                Divider {
                    x: -2,
                    y: 0,
                    cols: 4,
                },
                Divider {
                    x: 3,
                    y: 1,
                    cols: 4,
                },
                Divider {
                    x: 0,
                    y: 3,
                    cols: 4,
                },
            ],
            ..Scene::default()
        };
        let mut frame = Frame::default();
        compose(&scene, |_| None, ACCENT, &mut frame);
        assert_eq!(text(&frame), ["──  ", "   ─", "    "]);
    }
}

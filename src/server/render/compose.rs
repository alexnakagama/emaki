//! Draws a scene's panes and separators into a frame.

use std::ops::Range;

use super::{Frame, Scene};
use crate::layout::{PaneId, Placement};
use crate::term::{Cell, CellWidth, Color, Cursor, Snapshot};

const SEPARATOR: char = '│';
const FOCUSED: Color = Color::Indexed(2);
const UNFOCUSED: Color = Color::Indexed(8);

/// Draws `scene` into `into`, reusing its buffers. A pane without a snapshot is
/// blank, as is any part of a placement its snapshot does not reach.
pub fn compose<'a>(
    scene: &Scene,
    snapshot: impl Fn(PaneId) -> Option<&'a Snapshot>,
    into: &mut Frame,
) {
    into.size = scene.view;
    into.cursor = None;
    into.cells.clear();
    let len = usize::from(scene.view.cols) * usize::from(scene.view.rows);
    into.cells.resize(len, Cell::default());

    for placement in &scene.panes {
        if let Some(snapshot) = snapshot(placement.pane) {
            draw_pane(placement, snapshot, into);
        }
    }
    draw_separators(scene, into);
}

fn draw_pane(placement: &Placement, snapshot: &Snapshot, into: &mut Frame) {
    let x = i64::from(placement.x);
    let width = usize::from(into.size.cols);
    // The pane columns and rows that the placement, snapshot and view share.
    let cols = clip(x, placement.cols.min(snapshot.size.cols), into.size.cols);
    let rows = placement.rows.min(snapshot.size.rows).min(into.size.rows);

    for row in 0..usize::from(rows) {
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
            // `col` is in `cols`, so `x + col` is in the view.
            let to = row * width + (x + col as i64) as usize;
            into.cells[to] = if halved { half(cell) } else { cell.clone() };
        }
    }

    if placement.focused {
        into.cursor = snapshot
            .cursor
            .filter(|cursor| cols.contains(&usize::from(cursor.col)) && cursor.row < rows)
            .map(|cursor| Cursor {
                col: (x + i64::from(cursor.col)) as u16,
                row: cursor.row,
            });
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
fn half(cell: &Cell) -> Cell {
    Cell {
        ch: ' ',
        zerowidth: None,
        width: CellWidth::Narrow,
        ..*cell
    }
}

fn draw_separators(scene: &Scene, into: &mut Frame) {
    let focused = scene.panes.iter().find(|placement| placement.focused);
    let width = usize::from(into.size.cols);
    for &col in scene.separators.iter().filter(|&&col| col < into.size.cols) {
        let beside_focus = focused.is_some_and(|pane| {
            let (col, x) = (i64::from(col), i64::from(pane.x));
            col == x - 1 || col == x + i64::from(pane.cols)
        });
        let cell = Cell {
            ch: SEPARATOR,
            fg: if beside_focus { FOCUSED } else { UNFOCUSED },
            ..Cell::default()
        };
        for row in 0..usize::from(into.size.rows) {
            into.cells[row * width + usize::from(col)] = cell.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::Size;

    const PANE: PaneId = PaneId(1);
    const RED: Color = Color::Indexed(1);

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
            cols,
            rows,
            focused: true,
        }
    }

    fn draw(cols: u16, rows: u16, placement: Placement, snapshot: &Snapshot) -> Frame {
        let scene = Scene {
            view: Size { cols, rows },
            panes: vec![placement],
            separators: Vec::new(),
        };
        let mut frame = Frame::default();
        compose(&scene, |_| Some(snapshot), &mut frame);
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
            separators: Vec::new(),
        };
        compose(&scene, |_| None, &mut frame);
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
    fn separators_beside_the_focused_pane_are_green() {
        let scene = Scene {
            view: Size { cols: 8, rows: 2 },
            panes: vec![placement(2, 2, 2)],
            separators: vec![1, 4, 7],
        };
        let mut frame = Frame::default();
        compose(&scene, |_| None, &mut frame);
        assert_eq!(text(&frame), [" │  │  │", " │  │  │"]);
        let colors = [1, 4, 7].map(|col| frame.cells[col].fg);
        assert_eq!(colors, [FOCUSED, FOCUSED, UNFOCUSED]);
    }
}

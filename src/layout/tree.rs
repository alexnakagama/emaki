//! The split tree: panes that share an area, each split in two by a line.

use super::{Border, Line, PaneId, Side};

/// The fewest cells a pane is split down to.
const MIN_COLS: u16 = 2;
const MIN_ROWS: u16 = 1;

/// A rectangle of cells, relative to the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub cols: u16,
    pub rows: u16,
}

impl Area {
    /// Whether two panes and the line between them fit in it, on `side`.
    pub fn holds_two(self, side: Side) -> bool {
        match side {
            Side::Right => self.cols > 2 * MIN_COLS && self.rows >= MIN_ROWS,
            Side::Below => self.rows > 2 * MIN_ROWS && self.cols >= MIN_COLS,
        }
    }

    /// Its two parts on either side of a line, the first `first` cells long.
    fn halves(self, side: Side, first: u16, second: u16) -> (Self, Self) {
        let step = i32::from(first) + 1;
        match side {
            Side::Right => (
                Self {
                    cols: first,
                    ..self
                },
                Self {
                    x: self.x + step,
                    cols: second,
                    ..self
                },
            ),
            Side::Below => (
                Self {
                    rows: first,
                    ..self
                },
                Self {
                    y: self.y + step,
                    rows: second,
                    ..self
                },
            ),
        }
    }

    /// Its length across a line on `side`.
    fn len(self, side: Side) -> u16 {
        match side {
            Side::Right => self.cols,
            Side::Below => self.rows,
        }
    }
}

/// One pane, or two trees with a line between them.
#[derive(Debug, Clone)]
pub enum Tree {
    Pane(PaneId),
    Split(Box<Split>),
}

#[derive(Debug, Clone)]
pub struct Split {
    /// Where `second` sits, seen from `first`.
    side: Side,
    /// The share of `first`: `cells` out of `of` cells, the line not counted.
    cells: u16,
    of: u16,
    first: Tree,
    second: Tree,
}

impl Split {
    /// The lengths of the two sides in `area`: as near the share as both
    /// subtrees can bear.
    fn lengths(&self, area: Area) -> (u16, u16) {
        let free = area.len(self.side).saturating_sub(1);
        let (low, other) = (self.first.need(self.side), self.second.need(self.side));
        let (cells, of) = (u32::from(self.cells), u32::from(self.of.max(1)));
        // At most `free`, as `cells <= of`, so it fits in `u16`.
        let share = ((u32::from(free) * cells + of / 2) / of) as u16;
        let first = share.min(free.saturating_sub(other)).max(low);
        (first, free.saturating_sub(first).max(other))
    }

    /// Makes `first` `wanted` cells long in `area`, or as near as both subtrees
    /// can bear. Returns `false` if the line does not move.
    fn set_first(&mut self, wanted: i32, area: Area) -> bool {
        let free = area.len(self.side).saturating_sub(1);
        let low = i32::from(self.first.need(self.side));
        let high = i32::from(free) - i32::from(self.second.need(self.side));
        if high < low {
            return false;
        }
        // Within `0..=free`, so it fits in `u16`.
        let cells = wanted.clamp(low, high) as u16;
        if cells == self.lengths(area).0 {
            return false;
        }
        (self.cells, self.of) = (cells, free);
        true
    }
}

impl Tree {
    /// A tree of one pane.
    pub fn new(pane: PaneId) -> Self {
        Self::Pane(pane)
    }

    /// Splits `at` in half, putting `new` on its `side`. Returns `false` if
    /// `at` is not in the tree. Whether there is room is the caller's to check.
    pub fn split(&mut self, at: PaneId, new: PaneId, side: Side) -> bool {
        match self {
            Self::Pane(pane) if *pane == at => {
                *self = Self::Split(Box::new(Split {
                    side,
                    cells: 1,
                    of: 2,
                    first: Self::Pane(at),
                    second: Self::Pane(new),
                }));
                true
            }
            Self::Pane(_) => false,
            Self::Split(split) => {
                split.first.split(at, new, side) || split.second.split(at, new, side)
            }
        }
    }

    /// The tree without `pane`, its sibling taking the place of their split.
    /// `None` if nothing is left.
    pub fn remove(self, pane: PaneId) -> Option<Self> {
        match self {
            Self::Pane(id) => (id != pane).then_some(self),
            Self::Split(split) => {
                let Split {
                    side,
                    cells,
                    of,
                    first,
                    second,
                } = *split;
                match (first.remove(pane), second.remove(pane)) {
                    (Some(first), Some(second)) => Some(Self::Split(Box::new(Split {
                        side,
                        cells,
                        of,
                        first,
                        second,
                    }))),
                    (first, second) => first.or(second),
                }
            }
        }
    }

    /// Exchanges the places of `a` and `b`, the splits keeping their shares.
    /// Returns `false` if they are the same pane or either is missing.
    pub fn swap(&mut self, a: PaneId, b: PaneId) -> bool {
        if a == b || !self.contains(a) || !self.contains(b) {
            return false;
        }
        self.exchange(a, b);
        true
    }

    fn exchange(&mut self, a: PaneId, b: PaneId) {
        match self {
            Self::Pane(id) if *id == a => *id = b,
            Self::Pane(id) if *id == b => *id = a,
            Self::Pane(_) => {}
            Self::Split(split) => {
                split.first.exchange(a, b);
                split.second.exchange(a, b);
            }
        }
    }

    /// Shares every split out by the panes on each side along its axis.
    pub fn equalize(&mut self) {
        let Self::Split(split) = self else {
            return;
        };
        let first = split.first.weight(split.side);
        let second = split.second.weight(split.side);
        (split.cells, split.of) = (first, first.saturating_add(second));
        split.first.equalize();
        split.second.equalize();
    }

    /// Moves the nearest line on `side` around `pane`, making the pane `delta`
    /// cells longer across it, or shorter if negative. Returns `false` if there
    /// is no such line or it cannot move that way.
    pub fn resize(&mut self, pane: PaneId, side: Side, delta: i16, area: Area) -> bool {
        let area = self.spread(area);
        self.resize_in(pane, side, delta, area) == Some(true)
    }

    /// `None` if no line was found for `pane` here.
    fn resize_in(&mut self, pane: PaneId, side: Side, delta: i16, area: Area) -> Option<bool> {
        let Self::Split(split) = self else {
            return None;
        };
        let (first, second) = split.lengths(area);
        let (before, after) = area.halves(split.side, first, second);
        let in_first = split.first.contains(pane);
        let (child, inner) = if in_first {
            (&mut split.first, before)
        } else {
            (&mut split.second, after)
        };
        if let Some(moved) = child.resize_in(pane, side, delta, inner) {
            return Some(moved);
        }
        if split.side != side || !split.contains(pane) {
            return None;
        }
        let delta = i32::from(delta);
        let wanted = i32::from(first) + if in_first { delta } else { -delta };
        Some(split.set_first(wanted, area))
    }

    /// The split whose line holds the cell at `col` and `row` of `area`, named
    /// by the first pane of each side. `None` off the lines.
    pub fn border_at(&self, col: i32, row: i32, area: Area) -> Option<Border> {
        let mut found = None;
        self.walk(self.spread(area), &mut |_, _| {}, &mut |split, line| {
            let (across, along, at, from) = match line.side {
                Side::Right => (col, row, line.x, line.y),
                Side::Below => (row, col, line.y, line.x),
            };
            if across == at && (from..from + i32::from(line.len)).contains(&along) {
                found = Some(Border {
                    first: split.first.first_pane(),
                    second: split.second.first_pane(),
                });
            }
        });
        found
    }

    /// Moves the line of `border` to the pointer at `col` and `row` of `area`,
    /// as near as both sides can bear. Returns `false` if it does not move or
    /// either pane is missing.
    pub fn drag(&mut self, border: Border, col: i32, row: i32, area: Area) -> bool {
        let area = self.spread(area);
        self.drag_in(border, col, row, area)
    }

    fn drag_in(&mut self, border: Border, col: i32, row: i32, area: Area) -> bool {
        let Self::Split(split) = self else {
            return false;
        };
        let (first, second) = split.lengths(area);
        let (before, after) = area.halves(split.side, first, second);
        let firsts = (
            split.first.contains(border.first),
            split.first.contains(border.second),
        );
        match firsts {
            (true, true) => split.first.drag_in(border, col, row, before),
            (true, false) if split.second.contains(border.second) => {
                let wanted = match split.side {
                    Side::Right => col - area.x,
                    Side::Below => row - area.y,
                };
                split.set_first(wanted, area)
            }
            (false, false) => split.second.drag_in(border, col, row, after),
            _ => false,
        }
    }

    /// Where each pane is in `area`, from the first side of every split to the
    /// second. A tree too large for `area` reaches past its right or bottom.
    pub fn areas(&self, area: Area) -> Vec<(PaneId, Area)> {
        let mut areas = Vec::new();
        self.walk(
            self.spread(area),
            &mut |pane, at| areas.push((pane, at)),
            &mut |_, _| {},
        );
        areas
    }

    /// The line of every split, each before those within its sides.
    pub fn lines(&self, area: Area) -> Vec<Line> {
        let mut lines = Vec::new();
        self.walk(self.spread(area), &mut |_, _| {}, &mut |_, line| {
            lines.push(line)
        });
        lines
    }

    fn walk(
        &self,
        area: Area,
        pane: &mut impl FnMut(PaneId, Area),
        line: &mut impl FnMut(&Split, Line),
    ) {
        match self {
            Self::Pane(id) => pane(*id, area),
            Self::Split(split) => {
                let (first, second) = split.lengths(area);
                let (before, after) = area.halves(split.side, first, second);
                let between = match split.side {
                    Side::Right => Line {
                        side: split.side,
                        x: area.x + i32::from(first),
                        y: area.y,
                        len: area.rows,
                    },
                    Side::Below => Line {
                        side: split.side,
                        x: area.x,
                        y: area.y + i32::from(first),
                        len: area.cols,
                    },
                };
                line(split, between);
                split.first.walk(before, pane, line);
                split.second.walk(after, pane, line);
            }
        }
    }

    /// `area`, grown to what the splits need. A lone pane takes it as it is.
    fn spread(&self, area: Area) -> Area {
        match self {
            Self::Pane(_) => area,
            Self::Split(_) => Area {
                cols: area.cols.max(self.need(Side::Right)),
                rows: area.rows.max(self.need(Side::Below)),
                ..area
            },
        }
    }

    /// The fewest cells the tree fits in, across a line on `axis`.
    fn need(&self, axis: Side) -> u16 {
        match self {
            Self::Pane(_) => match axis {
                Side::Right => MIN_COLS,
                Side::Below => MIN_ROWS,
            },
            Self::Split(split) => {
                let (first, second) = (split.first.need(axis), split.second.need(axis));
                if split.side == axis {
                    first.saturating_add(second).saturating_add(1)
                } else {
                    first.max(second)
                }
            }
        }
    }

    /// How many panes follow one another across lines on `axis`, a split on
    /// the other axis counting as its larger side.
    fn weight(&self, axis: Side) -> u16 {
        match self {
            Self::Pane(_) => 1,
            Self::Split(split) => {
                let (first, second) = (split.first.weight(axis), split.second.weight(axis));
                if split.side == axis {
                    first.saturating_add(second)
                } else {
                    first.max(second)
                }
            }
        }
    }

    /// The panes on the other side of the split that `pane` is a side of.
    #[cfg(test)]
    pub fn sibling(&self, pane: PaneId) -> Vec<PaneId> {
        let Self::Split(split) = self else {
            return Vec::new();
        };
        let panes = |tree: &Self| {
            let area = Area {
                x: 0,
                y: 0,
                cols: 0,
                rows: 0,
            };
            tree.areas(area).into_iter().map(|(id, _)| id).collect()
        };
        match (&split.first, &split.second) {
            (Self::Pane(id), other) | (other, Self::Pane(id)) if *id == pane => panes(other),
            (first, _) if first.contains(pane) => first.sibling(pane),
            (_, second) => second.sibling(pane),
        }
    }

    /// The leftmost or topmost pane.
    fn first_pane(&self) -> PaneId {
        match self {
            Self::Pane(id) => *id,
            Self::Split(split) => split.first.first_pane(),
        }
    }

    fn contains(&self, pane: PaneId) -> bool {
        match self {
            Self::Pane(id) => *id == pane,
            Self::Split(split) => split.contains(pane),
        }
    }
}

impl Split {
    fn contains(&self, pane: PaneId) -> bool {
        self.first.contains(pane) || self.second.contains(pane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PaneId = PaneId(1);
    const B: PaneId = PaneId(2);
    const C: PaneId = PaneId(3);

    const VIEW: Area = area(0, 0, 80, 24);

    const fn area(x: i32, y: i32, cols: u16, rows: u16) -> Area {
        Area { x, y, cols, rows }
    }

    /// `A` on the left, `B` above `C` on the right.
    fn three() -> Tree {
        let mut tree = Tree::new(A);
        assert!(tree.split(A, B, Side::Right));
        assert!(tree.split(B, C, Side::Below));
        tree
    }

    fn sizes(tree: &Tree, view: Area) -> Vec<(u16, u16)> {
        let areas = tree.areas(view).into_iter();
        areas.map(|(_, a)| (a.cols, a.rows)).collect()
    }

    #[test]
    fn splits_in_half_with_a_line_between() {
        let tree = three();
        let areas = [
            (A, area(0, 0, 40, 24)),
            (B, area(41, 0, 39, 12)),
            (C, area(41, 13, 39, 11)),
        ];
        assert_eq!(tree.areas(VIEW), areas);
        let lines = [
            Line {
                side: Side::Right,
                x: 40,
                y: 0,
                len: 24,
            },
            Line {
                side: Side::Below,
                x: 41,
                y: 12,
                len: 39,
            },
        ];
        assert_eq!(tree.lines(VIEW), lines);
    }

    #[test]
    fn an_unknown_pane_is_neither_split_nor_removed() {
        let mut tree = Tree::new(A);
        assert!(!tree.split(B, C, Side::Right));
        assert_eq!(tree.remove(B).unwrap().areas(VIEW), [(A, VIEW)]);
    }

    #[test]
    fn the_sibling_takes_the_place_of_a_removed_pane() {
        let tree = three().remove(B).unwrap();
        assert_eq!(sizes(&tree, VIEW), [(40, 24), (39, 24)]);
        let tree = three().remove(A).unwrap();
        assert_eq!(sizes(&tree, VIEW), [(80, 12), (80, 11)]);
        assert!(Tree::new(A).remove(A).is_none());
    }

    #[test]
    fn resizing_moves_the_nearest_line_of_that_axis() {
        let mut tree = three();
        // `C` is right of the only vertical line, so it grows leftwards.
        assert!(tree.resize(C, Side::Right, 5, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(35, 24), (44, 12), (44, 11)]);
        assert!(tree.resize(B, Side::Below, -2, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(35, 24), (44, 10), (44, 13)]);
        // `A` has no horizontal line.
        assert!(!tree.resize(A, Side::Below, 1, VIEW));
        assert!(!tree.resize(PaneId(9), Side::Right, 1, VIEW));
    }

    #[test]
    fn resizing_stops_at_what_the_other_side_needs() {
        let mut tree = three();
        assert!(tree.resize(A, Side::Right, i16::MAX, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(77, 24), (2, 12), (2, 11)]);
        assert!(!tree.resize(A, Side::Right, 1, VIEW));
        assert!(tree.resize(A, Side::Right, i16::MIN, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(2, 24), (77, 12), (77, 11)]);
    }

    const fn border(first: PaneId, second: PaneId) -> Border {
        Border { first, second }
    }

    #[test]
    fn a_line_names_a_pane_from_each_side() {
        let tree = three();
        assert_eq!(tree.border_at(40, 0, VIEW), Some(border(A, B)));
        assert_eq!(tree.border_at(40, 23, VIEW), Some(border(A, B)));
        assert_eq!(tree.border_at(41, 12, VIEW), Some(border(B, C)));
        assert_eq!(tree.border_at(79, 12, VIEW), Some(border(B, C)));
        assert_eq!(tree.border_at(39, 0, VIEW), None);
        assert_eq!(tree.border_at(40, 24, VIEW), None);
        assert_eq!(tree.border_at(80, 12, VIEW), None);
        assert_eq!(Tree::new(A).border_at(0, 0, VIEW), None);
    }

    #[test]
    fn dragging_moves_a_line_to_the_pointer() {
        let mut tree = three();
        assert!(tree.drag(border(A, B), 30, 5, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(30, 24), (49, 12), (49, 11)]);
        assert!(!tree.drag(border(A, B), 30, 9, VIEW));
        assert!(tree.drag(border(B, C), 0, 4, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(30, 24), (49, 4), (49, 19)]);
        assert!(!tree.drag(border(B, C), 70, 4, VIEW));
    }

    #[test]
    fn dragging_stops_at_what_a_side_needs_and_comes_back() {
        let mut tree = three();
        assert!(tree.drag(border(A, B), 200, 0, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(77, 24), (2, 12), (2, 11)]);
        assert!(!tree.drag(border(A, B), 79, 0, VIEW));
        assert!(tree.drag(border(A, B), -5, 0, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(2, 24), (77, 12), (77, 11)]);
        assert!(tree.drag(border(A, B), 40, 0, VIEW));
        assert_eq!(sizes(&tree, VIEW), [(40, 24), (39, 12), (39, 11)]);
    }

    #[test]
    fn dragging_needs_both_panes() {
        let mut tree = three();
        let unknown = PaneId(9);
        for gone in [border(A, unknown), border(unknown, B), border(B, unknown)] {
            assert!(!tree.drag(gone, 10, 10, VIEW));
        }
        assert_eq!(sizes(&tree, VIEW), sizes(&three(), VIEW));
    }

    #[test]
    fn a_smaller_view_and_back_restores_the_sizes() {
        let mut tree = three();
        assert!(tree.resize(A, Side::Right, 7, VIEW));
        let before = sizes(&tree, VIEW);
        assert_ne!(sizes(&tree, area(0, 0, 31, 9)), before);
        assert_eq!(sizes(&tree, VIEW), before);
    }

    #[test]
    fn a_view_too_small_is_overflowed_rather_than_overlapped() {
        let tree = three();
        let view = area(0, 0, 1, 1);
        let areas = [
            (A, area(0, 0, 2, 3)),
            (B, area(3, 0, 2, 1)),
            (C, area(3, 2, 2, 1)),
        ];
        assert_eq!(tree.areas(view), areas);
        assert_eq!(Tree::new(A).areas(view), [(A, view)]);
    }

    #[test]
    fn equalizing_gives_panes_in_a_row_even_shares() {
        let mut tree = Tree::new(A);
        assert!(tree.split(A, B, Side::Right));
        assert!(tree.split(B, C, Side::Right));
        tree.equalize();
        assert_eq!(sizes(&tree, VIEW), [(26, 24), (26, 24), (26, 24)]);
    }

    #[test]
    fn equalizing_counts_a_split_on_the_other_axis_once() {
        let mut tree = three();
        assert!(tree.resize(A, Side::Right, 7, VIEW));
        assert!(tree.resize(B, Side::Below, -5, VIEW));
        tree.equalize();
        assert_eq!(sizes(&tree, VIEW), sizes(&three(), VIEW));
    }

    #[test]
    fn swapping_across_depths_keeps_the_areas() {
        let mut tree = three();
        assert!(tree.swap(A, C));
        let areas = [
            (C, area(0, 0, 40, 24)),
            (B, area(41, 0, 39, 12)),
            (A, area(41, 13, 39, 11)),
        ];
        assert_eq!(tree.areas(VIEW), areas);
        assert!(!tree.swap(A, A));
        assert!(!tree.swap(A, PaneId(9)));
        assert!(!tree.swap(PaneId(9), A));
        assert_eq!(tree.areas(VIEW), areas);
    }
}

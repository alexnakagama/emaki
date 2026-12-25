//! Pure layout model: workspaces, each splitting its view between its panes.

mod tree;
mod workspaces;

use tree::{Area, Tree};
pub use workspaces::Workspaces;

/// Identifies a pane. The caller allocates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);

/// Where a pane sits relative to the viewport, unclipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub pane: PaneId,
    /// Left edge in cells from the left of the view; may be negative.
    pub x: i32,
    /// Top edge in cells from the top of the view; may be negative.
    pub y: i32,
    pub cols: u16,
    pub rows: u16,
    pub focused: bool,
}

impl Placement {
    /// Whether any cell of the pane lies in a view of `cols` by `rows`.
    pub fn overlaps(&self, cols: u16, rows: u16) -> bool {
        let (x, y) = (i64::from(self.x), i64::from(self.y));
        x < i64::from(cols)
            && x + i64::from(self.cols) > 0
            && y < i64::from(rows)
            && y + i64::from(self.rows) > 0
    }
}

/// Where the second of two parts sits, seen from the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Right,
    Below,
}

/// A straight part of the border between panes, one cell thick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// `Right` is a vertical line, between a part and the one right of it;
    /// `Below` a horizontal one.
    pub side: Side,
    /// Its first cell, in cells from the left and top of the view; may be
    /// negative.
    pub x: i32,
    pub y: i32,
    pub len: u16,
}

/// One view and the panes that split it.
#[derive(Debug, Clone)]
pub struct Workspace {
    id: u64,
    tree: Option<Tree>,
    /// The panes of the tree from the least recently focused to the focused one.
    recent: Vec<PaneId>,
    view_cols: u16,
    view_rows: u16,
}

impl Workspace {
    /// An empty workspace. Sizes of 0 are raised to 1.
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            id: 0,
            tree: None,
            recent: Vec::new(),
            view_cols: cols.max(1),
            view_rows: rows.max(1),
        }
    }

    /// Tells this workspace apart from the others of a `Workspaces`; 0 outside
    /// one.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Splits the focused pane along its longer side, cells being about twice
    /// as tall as wide, and focuses `pane`. In an empty workspace it takes the
    /// view. Returns `false` if `pane` is already open or there is no room.
    pub fn open(&mut self, pane: PaneId) -> bool {
        let wide = self
            .focused_area()
            .is_some_and(|area| u32::from(area.cols) > 2 * u32::from(area.rows));
        if wide {
            self.open_on(pane, Side::Right)
        } else {
            self.open_on(pane, Side::Below)
        }
    }

    /// As `open`, putting `pane` right of the focused one.
    pub fn open_right(&mut self, pane: PaneId) -> bool {
        self.open_on(pane, Side::Right)
    }

    /// As `open`, putting `pane` below the focused one.
    pub fn open_below(&mut self, pane: PaneId) -> bool {
        self.open_on(pane, Side::Below)
    }

    fn open_on(&mut self, pane: PaneId, side: Side) -> bool {
        if self.recent.contains(&pane) {
            return false;
        }
        let Some((at, area)) = self.focused().zip(self.focused_area()) else {
            self.tree = Some(Tree::new(pane));
            self.recent.push(pane);
            return true;
        };
        if !area.holds_two(side) {
            return false;
        }
        let split = self
            .tree
            .as_mut()
            .is_some_and(|tree| tree.split(at, pane, side));
        if split {
            self.recent.push(pane);
        }
        split
    }

    /// Closes `pane`, its sibling taking its room. Closing the focused pane
    /// focuses the one focused most recently before it. Returns `false` if
    /// `pane` is unknown.
    pub fn close(&mut self, pane: PaneId) -> bool {
        let Some(at) = self.recency(pane) else {
            return false;
        };
        self.recent.remove(at);
        self.tree = self.tree.take().and_then(|tree| tree.remove(pane));
        true
    }

    /// Focuses `pane`. Returns `false` if it is unknown or already focused.
    pub fn focus(&mut self, pane: PaneId) -> bool {
        match self.recency(pane) {
            Some(at) if at + 1 < self.recent.len() => {
                self.recent.remove(at);
                self.recent.push(pane);
                true
            }
            _ => false,
        }
    }

    /// Focuses the pane across the line left of the focused one; of several,
    /// the one focused most recently.
    pub fn focus_left(&mut self) -> bool {
        self.focus_beside(|from, to| right_of(to) + 1 == from.x && share_rows(from, to))
    }

    /// As `focus_left`, to the right.
    pub fn focus_right(&mut self) -> bool {
        self.focus_beside(|from, to| right_of(from) + 1 == to.x && share_rows(from, to))
    }

    /// As `focus_left`, upwards.
    pub fn focus_up(&mut self) -> bool {
        self.focus_beside(|from, to| bottom_of(to) + 1 == from.y && share_cols(from, to))
    }

    /// As `focus_left`, downwards.
    pub fn focus_down(&mut self) -> bool {
        self.focus_beside(|from, to| bottom_of(from) + 1 == to.y && share_cols(from, to))
    }

    /// Focuses the most recent of the panes `beside` says touch the focused one.
    fn focus_beside(&mut self, beside: impl Fn(Area, Area) -> bool) -> bool {
        let Some(from) = self.focused_area() else {
            return false;
        };
        let next = self
            .areas()
            .into_iter()
            .filter(|&(_, to)| beside(from, to))
            .max_by_key(|&(pane, _)| self.recency(pane));
        next.is_some_and(|(pane, _)| self.focus(pane))
    }

    /// The focused pane, or `None` if the workspace is empty.
    pub fn focused(&self) -> Option<PaneId> {
        self.recent.last().copied()
    }

    /// Makes the focused pane `delta` cells wider, or narrower if negative,
    /// by moving the nearest vertical line around it. Returns `false` if there
    /// is none or it cannot move that way.
    pub fn adjust_width(&mut self, delta: i16) -> bool {
        self.adjust(Side::Right, delta)
    }

    /// As `adjust_width`, for the height and the nearest horizontal line.
    pub fn adjust_height(&mut self, delta: i16) -> bool {
        self.adjust(Side::Below, delta)
    }

    fn adjust(&mut self, side: Side, delta: i16) -> bool {
        let (pane, view) = (self.focused(), self.view_area());
        match (&mut self.tree, pane) {
            (Some(tree), Some(pane)) => tree.resize(pane, side, delta, view),
            _ => false,
        }
    }

    /// Changes the view size, raising 0 to 1.
    pub fn set_view(&mut self, cols: u16, rows: u16) {
        self.view_cols = cols.max(1);
        self.view_rows = rows.max(1);
    }

    /// The view size as `(cols, rows)`.
    pub fn view(&self) -> (u16, u16) {
        (self.view_cols, self.view_rows)
    }

    /// The borders between panes, including those beyond a view too small for
    /// them.
    pub fn lines(&self) -> impl Iterator<Item = Line> {
        let view = self.view_area();
        let lines = self.tree.as_ref().map(|tree| tree.lines(view));
        lines.into_iter().flatten()
    }

    /// Every pane, in the order of the splits: left before right and top before
    /// bottom. A view too small for them leaves some outside it.
    pub fn panes(&self) -> impl Iterator<Item = Placement> {
        let focused = self.focused();
        self.areas().into_iter().map(move |(pane, area)| Placement {
            pane,
            x: area.x,
            y: area.y,
            cols: area.cols,
            rows: area.rows,
            focused: Some(pane) == focused,
        })
    }

    /// The pane holding the cell at `col` and `row` of the view. `None` on a
    /// line, or anywhere else without a pane.
    pub fn pane_at(&self, col: u16, row: u16) -> Option<Placement> {
        if col >= self.view_cols || row >= self.view_rows {
            return None;
        }
        let (col, row) = (i32::from(col), i32::from(row));
        self.panes().find(|placement| {
            (placement.x..placement.x + i32::from(placement.cols)).contains(&col)
                && (placement.y..placement.y + i32::from(placement.rows)).contains(&row)
        })
    }

    fn view_area(&self) -> Area {
        Area {
            x: 0,
            y: 0,
            cols: self.view_cols,
            rows: self.view_rows,
        }
    }

    fn areas(&self) -> Vec<(PaneId, Area)> {
        let view = self.view_area();
        self.tree
            .as_ref()
            .map_or_else(Vec::new, |tree| tree.areas(view))
    }

    fn focused_area(&self) -> Option<Area> {
        let focused = self.focused()?;
        self.areas()
            .into_iter()
            .find_map(|(pane, area)| (pane == focused).then_some(area))
    }

    /// Where `pane` is in the order of last focus.
    fn recency(&self, pane: PaneId) -> Option<usize> {
        self.recent.iter().position(|&id| id == pane)
    }
}

/// The column right of the last one of `area`.
fn right_of(area: Area) -> i32 {
    area.x + i32::from(area.cols)
}

/// The row below the last one of `area`.
fn bottom_of(area: Area) -> i32 {
    area.y + i32::from(area.rows)
}

fn share_rows(a: Area, b: Area) -> bool {
    a.y < bottom_of(b) && b.y < bottom_of(a)
}

fn share_cols(a: Area, b: Area) -> bool {
    a.x < right_of(b) && b.x < right_of(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PaneId = PaneId(1);
    const B: PaneId = PaneId(2);
    const C: PaneId = PaneId(3);
    const D: PaneId = PaneId(4);

    fn workspace(panes: &[PaneId]) -> Workspace {
        let mut ws = Workspace::new(80, 24);
        for &pane in panes {
            assert!(ws.open(pane));
        }
        ws
    }

    fn order(ws: &Workspace) -> Vec<PaneId> {
        ws.panes().map(|p| p.pane).collect()
    }

    /// `(x, y, cols, rows)` of every pane.
    fn areas(ws: &Workspace) -> Vec<(i32, i32, u16, u16)> {
        ws.panes().map(|p| (p.x, p.y, p.cols, p.rows)).collect()
    }

    #[test]
    fn open_splits_the_longer_side_of_the_focused_pane() {
        let ws = workspace(&[A, B, C]);
        assert_eq!(
            areas(&ws),
            [(0, 0, 40, 24), (41, 0, 39, 12), (41, 13, 39, 11)]
        );
        assert_eq!(ws.focused(), Some(C));
    }

    #[test]
    fn open_on_a_side_ignores_the_shape() {
        let mut ws = workspace(&[A]);
        assert!(ws.open_below(B));
        assert!(ws.open_right(C));
        assert_eq!(
            areas(&ws),
            [(0, 0, 80, 12), (0, 13, 40, 11), (41, 13, 39, 11)]
        );
    }

    #[test]
    fn open_refuses_a_pane_it_has_no_room_for() {
        let mut ws = Workspace::new(4, 2);
        assert!(ws.open(A));
        assert!(!ws.open(B));
        assert!(!ws.open_right(B));
        assert!(!ws.open_below(B));
        ws.set_view(5, 2);
        assert!(!ws.open_below(B));
        assert!(ws.open_right(B));
        assert_eq!(areas(&ws), [(0, 0, 2, 2), (3, 0, 2, 2)]);
    }

    #[test]
    fn open_ignores_a_duplicate() {
        let mut ws = workspace(&[A, B]);
        assert!(!ws.open(A));
        assert!(!ws.open_below(B));
        assert_eq!(order(&ws), [A, B]);
        assert_eq!(ws.focused(), Some(B));
    }

    #[test]
    fn close_returns_to_the_most_recent_pane() {
        let mut ws = workspace(&[A, B, C]);
        ws.focus(A);
        ws.focus(C);
        assert!(ws.close(C));
        assert_eq!(ws.focused(), Some(A));
        assert!(ws.close(B));
        assert_eq!(ws.focused(), Some(A));
        assert!(!ws.close(B));
        assert!(ws.close(A));
        assert_eq!(ws.focused(), None);
        assert_eq!(ws.panes().count(), 0);
    }

    #[test]
    fn focus_moves_to_the_most_recent_neighbour() {
        let mut ws = workspace(&[A, B, C]);
        assert!(!ws.focus_down());
        assert!(!ws.focus_right());
        assert!(ws.focus_up());
        assert!(ws.focus_left());
        assert_eq!(ws.focused(), Some(A));
        assert!(!ws.focus_left());
        // Back to the one it came from, not the other one touching.
        assert!(ws.focus_right());
        assert_eq!(ws.focused(), Some(B));
        assert!(ws.focus_down());
        assert!(ws.focus_left());
        assert!(ws.focus_right());
        assert_eq!(ws.focused(), Some(C));
    }

    #[test]
    fn focus_only_crosses_to_panes_it_touches() {
        let mut ws = workspace(&[A, B]);
        assert!(ws.focus(A));
        assert!(ws.open_below(C));
        assert!(ws.focus(B));
        assert!(ws.open_below(D));
        assert!(ws.focus_left());
        assert_eq!(ws.focused(), Some(C));
        assert!(ws.focus_right());
        assert_eq!(ws.focused(), Some(D));
    }

    #[test]
    fn focus_is_empty_without_panes() {
        let mut ws = workspace(&[]);
        assert_eq!(ws.focused(), None);
        assert!(!ws.focus_left());
        assert!(!ws.focus_down());
        assert!(!ws.focus(A));
        assert!(!ws.close(A));
        assert!(!ws.adjust_width(1));
        assert!(!ws.adjust_height(1));
        assert_eq!(ws.lines().count(), 0);
    }

    #[test]
    fn adjusting_resizes_the_focused_pane_across_its_nearest_line() {
        let mut ws = workspace(&[A, B, C]);
        assert!(ws.adjust_width(5));
        assert!(ws.adjust_height(2));
        assert_eq!(
            areas(&ws),
            [(0, 0, 35, 24), (36, 0, 44, 10), (36, 11, 44, 13)]
        );
        ws.close(A);
        assert!(!ws.adjust_width(5));
    }

    #[test]
    fn pane_at_finds_panes_but_not_the_lines_between_them() {
        let ws = workspace(&[A, B, C]);
        let at = |col, row| ws.pane_at(col, row).map(|placement| placement.pane);
        assert_eq!(at(0, 0), Some(A));
        assert_eq!(at(39, 23), Some(A));
        assert_eq!(at(40, 0), None);
        assert_eq!(at(41, 12), None);
        assert_eq!(at(41, 0), Some(B));
        assert_eq!(at(79, 23), Some(C));
        assert_eq!(at(80, 0), None);
        assert_eq!(at(0, 24), None);
    }

    #[test]
    fn view_change_shares_the_new_size_the_same_way() {
        let mut ws = workspace(&[A, B, C]);
        let before = areas(&ws);
        ws.set_view(0, 0);
        assert_eq!(ws.view(), (1, 1));
        assert!(ws.panes().all(|p| p.cols == 2 && p.rows >= 1));
        ws.set_view(80, 24);
        assert_eq!(areas(&ws), before);
    }

    #[derive(Debug, Clone, Copy)]
    enum Op {
        Open,
        OpenRight,
        OpenBelow,
        Close(PaneId),
        Focus(PaneId),
        FocusLeft,
        FocusRight,
        FocusUp,
        FocusDown,
        AdjustWidth(i16),
        AdjustHeight(i16),
        SetView(u16, u16),
    }

    const OPS: [Op; 19] = [
        Op::Open,
        Op::OpenRight,
        Op::OpenBelow,
        Op::Close(PaneId(0)),
        Op::Close(PaneId(1)),
        Op::Close(PaneId(2)),
        Op::Focus(PaneId(0)),
        Op::Focus(PaneId(2)),
        Op::FocusLeft,
        Op::FocusRight,
        Op::FocusUp,
        Op::FocusDown,
        Op::AdjustWidth(i16::MAX),
        Op::AdjustWidth(-7),
        Op::AdjustHeight(i16::MAX),
        Op::AdjustHeight(-3),
        Op::SetView(1, 1),
        Op::SetView(20, 4),
        Op::SetView(81, 24),
    ];

    /// Applies `op`, numbering opened panes from `next`.
    fn apply(ws: &mut Workspace, next: &mut u64, op: Op) {
        let pane = PaneId(*next);
        match op {
            Op::Open => *next += u64::from(ws.open(pane)),
            Op::OpenRight => *next += u64::from(ws.open_right(pane)),
            Op::OpenBelow => *next += u64::from(ws.open_below(pane)),
            Op::Close(pane) => _ = ws.close(pane),
            Op::Focus(pane) => _ = ws.focus(pane),
            Op::FocusLeft => _ = ws.focus_left(),
            Op::FocusRight => _ = ws.focus_right(),
            Op::FocusUp => _ = ws.focus_up(),
            Op::FocusDown => _ = ws.focus_down(),
            Op::AdjustWidth(delta) => _ = ws.adjust_width(delta),
            Op::AdjustHeight(delta) => _ = ws.adjust_height(delta),
            Op::SetView(cols, rows) => ws.set_view(cols, rows),
        }
    }

    /// `(x, y, cols, rows)` of every pane and line.
    fn rects(ws: &Workspace) -> Vec<(i32, i32, i32, i32)> {
        let panes = ws.panes().map(|p| (p.x, p.y, p.cols.into(), p.rows.into()));
        let lines = ws.lines().map(|line| match line.side {
            Side::Right => (line.x, line.y, 1, line.len.into()),
            Side::Below => (line.x, line.y, line.len.into(), 1),
        });
        panes.chain(lines).collect()
    }

    /// Whether the view holds every pane and line.
    fn holds(ws: &Workspace) -> bool {
        let (cols, rows) = (i32::from(ws.view_cols), i32::from(ws.view_rows));
        rects(ws)
            .iter()
            .all(|&(x, y, w, h)| x + w <= cols && y + h <= rows)
    }

    /// Panes and lines never overlap, and fill the view if it holds them all.
    fn check_cover(ws: &Workspace, history: &[Op]) {
        let rects = rects(ws);
        for (at, &(x, y, w, h)) in rects.iter().enumerate() {
            for &(left, top, cols, rows) in &rects[at + 1..] {
                let apart = x + w <= left || left + cols <= x || y + h <= top || top + rows <= y;
                assert!(apart, "{history:?}");
            }
        }
        if holds(ws) && ws.focused().is_some() {
            let covered: i32 = rects.iter().map(|&(_, _, w, h)| w * h).sum();
            let view = i32::from(ws.view_cols) * i32::from(ws.view_rows);
            assert_eq!(covered, view, "{history:?}");
        }
    }

    /// Only the panes the last operation may resize have another size. In a
    /// view too small for the tree, what one frees any other may take.
    fn check_sizes(before: &Workspace, after: &Workspace, history: &[Op]) {
        let Some(&op) = history.last() else {
            return;
        };
        if !holds(before) {
            return;
        }
        for old in before.panes() {
            let Some(new) = after.panes().find(|p| p.pane == old.pane) else {
                continue;
            };
            let (same_cols, same_rows) = (new.cols == old.cols, new.rows == old.rows);
            let allowed = match op {
                Op::Open | Op::OpenRight | Op::OpenBelow => {
                    (same_cols && same_rows) || before.focused() == Some(old.pane)
                }
                Op::Close(closed) => {
                    let sibling = before.tree.as_ref().map(|tree| tree.sibling(closed));
                    (same_cols && same_rows) || sibling.is_some_and(|s| s.contains(&old.pane))
                }
                Op::Focus(_) | Op::FocusLeft | Op::FocusRight | Op::FocusUp | Op::FocusDown => {
                    same_cols && same_rows
                }
                Op::AdjustWidth(_) => same_rows,
                Op::AdjustHeight(_) => same_cols,
                Op::SetView(..) => true,
            };
            assert!(allowed, "{:?} resized: {history:?}", old.pane);
        }
    }

    fn check(before: &Workspace, after: &Workspace, history: &[Op]) {
        let panes: Vec<_> = after.panes().collect();
        assert_eq!(panes.len(), after.recent.len(), "{history:?}");
        let focused = panes.iter().filter(|p| p.focused).count();
        assert_eq!(focused, usize::from(!panes.is_empty()), "{history:?}");
        check_cover(after, history);
        check_sizes(before, after, history);
    }

    fn explore(ws: &Workspace, next: u64, depth: usize, history: &mut Vec<Op>) {
        if depth == 0 {
            return;
        }
        for op in OPS {
            let (mut after, mut next) = (ws.clone(), next);
            history.push(op);
            apply(&mut after, &mut next, op);
            check(ws, &after, history);
            explore(&after, next, depth - 1, history);
            history.pop();
        }
    }

    #[test]
    fn invariants_hold_over_every_short_sequence() {
        explore(&Workspace::new(80, 24), 0, 5, &mut Vec::new());
    }
}

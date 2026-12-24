//! Pure layout model: a horizontal strip of columns seen through a viewport.

mod width;

pub use width::Width;

/// Cells between neighbouring columns.
const SEPARATOR: i64 = 1;

/// Identifies a pane. The caller allocates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);

#[derive(Debug, Clone, Copy)]
struct Column {
    pane: PaneId,
    width: Width,
}

/// Where a column sits relative to the viewport, unclipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub pane: PaneId,
    /// Left edge in cells from the left of the view; may be negative.
    pub x: i32,
    pub cols: u16,
    pub rows: u16,
    pub focused: bool,
}

/// One strip of single-pane columns and the view onto it.
#[derive(Debug, Clone)]
pub struct Workspace {
    columns: Vec<Column>,
    /// Index of the focused column; 0 while empty.
    focus: usize,
    view_cols: u16,
    view_rows: u16,
    /// Strip position shown at the left edge of the view.
    scroll: i64,
}

impl Workspace {
    /// An empty workspace. Sizes of 0 are raised to 1.
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            columns: Vec::new(),
            focus: 0,
            view_cols: cols.max(1),
            view_rows: rows.max(1),
            scroll: 0,
        }
    }

    /// Opens a column right of the focused one and focuses it. Returns `false`
    /// if `pane` is already open.
    pub fn open(&mut self, pane: PaneId, width: Width) -> bool {
        if self.index_of(pane).is_some() {
            return false;
        }
        let at = if self.columns.is_empty() {
            0
        } else {
            self.focus + 1
        };
        self.columns.insert(at, Column { pane, width });
        self.focus = at;
        self.follow_focus();
        true
    }

    /// Closes the column holding `pane`. Closing the focused column focuses its
    /// left neighbour, or else the new first column. Returns `false` if `pane`
    /// is unknown.
    pub fn close(&mut self, pane: PaneId) -> bool {
        let Some(at) = self.index_of(pane) else {
            return false;
        };
        // Where the focused column is on screen, to keep it there if it survives.
        let screen_x = (at != self.focus).then(|| self.start_of(self.focus) - self.scroll);
        self.columns.remove(at);
        if at <= self.focus {
            self.focus = self.focus.saturating_sub(1);
        }
        if let Some(screen_x) = screen_x {
            self.scroll = self.start_of(self.focus) - screen_x;
        }
        self.follow_focus();
        true
    }

    /// Focuses `pane`. Returns `false` if it is unknown or already focused.
    pub fn focus(&mut self, pane: PaneId) -> bool {
        match self.index_of(pane) {
            Some(at) => self.focus_index(at),
            None => false,
        }
    }

    /// Focuses the column to the left, stopping at the first.
    pub fn focus_left(&mut self) -> bool {
        match self.focus.checked_sub(1) {
            Some(at) => self.focus_index(at),
            None => false,
        }
    }

    /// Focuses the column to the right, stopping at the last.
    pub fn focus_right(&mut self) -> bool {
        self.focus_index(self.focus + 1)
    }

    /// The focused pane, or `None` if the workspace is empty.
    pub fn focused(&self) -> Option<PaneId> {
        self.columns.get(self.focus).map(|column| column.pane)
    }

    /// Sets the focused column's width. Returns `false` if the workspace is
    /// empty or the column already asks for `width`.
    pub fn set_width(&mut self, width: Width) -> bool {
        let Some(column) = self.columns.get_mut(self.focus) else {
            return false;
        };
        if column.width == width {
            return false;
        }
        column.width = width;
        self.follow_focus();
        true
    }

    /// Moves the focused column to the next wider preset, wrapping after
    /// `Full`. Returns `false` if the workspace is empty.
    pub fn cycle_width(&mut self) -> bool {
        match self.columns.get(self.focus) {
            Some(column) => self.set_width(column.width.next_preset(self.view_cols)),
            None => false,
        }
    }

    /// Grows or shrinks the focused column by `delta` cells, within the view.
    /// Returns `false`, keeping the width as it was, if its size cannot change.
    pub fn adjust_width(&mut self, delta: i16) -> bool {
        let Some(column) = self.columns.get(self.focus) else {
            return false;
        };
        let current = column.width.resolve(self.view_cols);
        let wanted = i32::from(current) + i32::from(delta);
        // Within `1..=view_cols`, so it fits in `u16`.
        let cells = wanted.clamp(1, i32::from(self.view_cols)) as u16;
        cells != current && self.set_width(Width::Cells(cells))
    }

    /// Changes the view size, raising 0 to 1.
    pub fn set_view(&mut self, cols: u16, rows: u16) {
        self.view_cols = cols.max(1);
        self.view_rows = rows.max(1);
        self.follow_focus();
    }

    /// The view size as `(cols, rows)`.
    pub fn view(&self) -> (u16, u16) {
        (self.view_cols, self.view_rows)
    }

    /// The view columns holding a separator, from left to right.
    pub fn separators(&self) -> impl Iterator<Item = u16> {
        let view = i64::from(self.view_cols);
        self.columns()
            .skip(1)
            .map(|placement| i64::from(placement.x) - SEPARATOR)
            .filter(move |x| (0..view).contains(x))
            // Within `0..view`, so it fits in `u16`.
            .map(|x| x as u16)
    }

    /// Every column from left to right, including those outside the view.
    pub fn columns(&self) -> impl Iterator<Item = Placement> {
        let mut start = 0;
        self.columns.iter().enumerate().map(move |(at, column)| {
            let cols = column.width.resolve(self.view_cols);
            let x = start - self.scroll;
            start += i64::from(cols) + SEPARATOR;
            Placement {
                pane: column.pane,
                x: x.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
                cols,
                rows: self.view_rows,
                focused: at == self.focus,
            }
        })
    }

    /// The columns that overlap the view, from left to right.
    pub fn visible(&self) -> impl Iterator<Item = Placement> {
        let view = i64::from(self.view_cols);
        self.columns().filter(move |placement| {
            let x = i64::from(placement.x);
            x < view && x + i64::from(placement.cols) > 0
        })
    }

    /// Strip position of the left edge of column `at`.
    fn start_of(&self, at: usize) -> i64 {
        self.columns[..at.min(self.columns.len())]
            .iter()
            .map(|column| i64::from(column.width.resolve(self.view_cols)) + SEPARATOR)
            .sum()
    }

    /// Scrolls the minimum needed to show the whole focused column, without
    /// going past either end of the strip.
    fn follow_focus(&mut self) {
        let Some(column) = self.columns.get(self.focus) else {
            self.scroll = 0;
            return;
        };
        let view = i64::from(self.view_cols);
        let start = self.start_of(self.focus);
        let end = start + i64::from(column.width.resolve(self.view_cols));
        // The column is never wider than the view, so `end - view <= start`.
        let nearest = self.scroll.clamp(end - view, start);
        let strip = self.start_of(self.columns.len()) - SEPARATOR;
        self.scroll = nearest.clamp(0, (strip - view).max(0));
    }

    fn focus_index(&mut self, at: usize) -> bool {
        if at >= self.columns.len() || at == self.focus {
            return false;
        }
        self.focus = at;
        self.follow_focus();
        true
    }

    fn index_of(&self, pane: PaneId) -> Option<usize> {
        self.columns.iter().position(|column| column.pane == pane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PaneId = PaneId(1);
    const B: PaneId = PaneId(2);
    const C: PaneId = PaneId(3);

    fn workspace(panes: &[PaneId]) -> Workspace {
        let mut ws = Workspace::new(80, 24);
        for &pane in panes {
            assert!(ws.open(pane, Width::Half));
        }
        ws
    }

    fn order(ws: &Workspace) -> Vec<PaneId> {
        ws.columns.iter().map(|column| column.pane).collect()
    }

    /// `(x, cols)` of every column.
    fn spans(ws: &Workspace) -> Vec<(i32, u16)> {
        ws.columns().map(|p| (p.x, p.cols)).collect()
    }

    fn shown(ws: &Workspace) -> Vec<PaneId> {
        ws.visible().map(|p| p.pane).collect()
    }

    #[test]
    fn view_is_empty_without_columns() {
        let ws = workspace(&[]);
        assert_eq!(ws.columns().count(), 0);
        assert_eq!(ws.visible().count(), 0);
    }

    #[test]
    fn view_fits_two_halves() {
        let ws = workspace(&[A, B]);
        assert_eq!(spans(&ws), [(0, 39), (40, 39)]);
        assert!(
            ws.columns()
                .all(|p| p.rows == 24 && p.focused == (p.pane == B))
        );
    }

    #[test]
    fn view_scrolls_the_minimum_to_follow_focus() {
        let mut ws = workspace(&[A, B, C]);
        // The strip is 119 wide, so showing C scrolls by 39.
        assert_eq!(spans(&ws), [(-39, 39), (1, 39), (41, 39)]);
        ws.focus_left();
        assert_eq!(spans(&ws), [(-39, 39), (1, 39), (41, 39)]);
        ws.focus_left();
        assert_eq!(spans(&ws), [(0, 39), (40, 39), (80, 39)]);
        assert_eq!(shown(&ws), [A, B]);
    }

    #[test]
    fn view_never_passes_the_end_of_the_strip() {
        let mut ws = workspace(&[A, B, C]);
        ws.close(C);
        assert_eq!(spans(&ws), [(0, 39), (40, 39)]);
    }

    #[test]
    fn view_keeps_focus_in_place_when_a_column_to_the_left_closes() {
        let mut ws = workspace(&[]);
        for pane in 1..=5 {
            ws.open(PaneId(pane), Width::Half);
        }
        ws.focus(C);
        ws.focus(PaneId(4));
        let x = |ws: &Workspace| ws.columns().find(|p| p.focused).map(|p| p.x);
        let before = x(&ws);
        assert!(ws.close(B));
        assert_eq!(x(&ws), before);
    }

    #[test]
    fn view_change_resolves_widths_again_and_follows_focus() {
        let mut ws = workspace(&[A, B, C]);
        ws.set_view(100, 30);
        assert_eq!(spans(&ws), [(-49, 49), (1, 49), (51, 49)]);
        assert!(ws.columns().all(|p| p.rows == 30));
        ws.set_view(0, 0);
        assert_eq!(spans(&ws), [(-4, 1), (-2, 1), (0, 1)]);
        assert_eq!(shown(&ws), [C]);
    }

    fn separators_of(ws: &Workspace) -> Vec<u16> {
        ws.separators().collect()
    }

    #[test]
    fn separators_sit_left_of_every_column_but_the_first() {
        assert_eq!(separators_of(&workspace(&[])), [] as [u16; 0]);
        assert_eq!(separators_of(&workspace(&[A])), [] as [u16; 0]);
        let mut ws = workspace(&[A, B]);
        assert_eq!(ws.view(), (80, 24));
        assert_eq!(separators_of(&ws), [39]);
        ws.set_view(0, 0);
        assert_eq!(ws.view(), (1, 1));
    }

    #[test]
    fn separators_outside_the_view_are_left_out() {
        let mut ws = workspace(&[A, B, C]);
        // Scrolled by 39: the one left of B is at 0, the one left of C at 40.
        assert_eq!(separators_of(&ws), [0, 40]);
        ws.focus(A);
        // The one left of C is at 79, the last column of the view.
        assert_eq!(separators_of(&ws), [39, 79]);
        ws.set_width(Width::Full);
        assert_eq!(separators_of(&ws), [] as [u16; 0]);
    }

    fn widths(ws: &Workspace) -> Vec<u16> {
        ws.columns().map(|p| p.cols).collect()
    }

    #[test]
    fn resize_does_nothing_without_columns() {
        let mut ws = workspace(&[]);
        assert!(!ws.set_width(Width::Full));
        assert!(!ws.cycle_width());
        assert!(!ws.adjust_width(1));
    }

    #[test]
    fn resize_changes_only_the_focused_column_and_follows_it() {
        let mut ws = workspace(&[A, B]);
        assert!(ws.set_width(Width::Full));
        assert!(!ws.set_width(Width::Full));
        assert_eq!(spans(&ws), [(-40, 39), (0, 80)]);
    }

    #[test]
    fn resize_cycles_through_the_presets() {
        let mut ws = workspace(&[A]);
        let seen = [(); 4].map(|()| {
            assert!(ws.cycle_width());
            widths(&ws)[0]
        });
        assert_eq!(seen, [53, 80, 26, 39]);
    }

    #[test]
    fn resize_cycles_from_a_fixed_width_to_the_next_wider_preset() {
        for (cells, expected) in [(1, 26), (26, 39), (45, 53), (60, 80), (80, 26)] {
            let mut ws = workspace(&[A]);
            ws.set_width(Width::Cells(cells));
            assert!(ws.cycle_width());
            assert_eq!(widths(&ws), [expected], "from {cells}");
        }
    }

    #[test]
    fn resize_adjusts_within_the_view() {
        let mut ws = workspace(&[A]);
        assert!(ws.adjust_width(5));
        assert_eq!(ws.columns[0].width, Width::Cells(44));
        assert!(ws.adjust_width(i16::MAX));
        assert_eq!(ws.columns[0].width, Width::Cells(80));
        assert!(!ws.adjust_width(1));
        assert!(ws.adjust_width(i16::MIN));
        assert_eq!(ws.columns[0].width, Width::Cells(1));
        assert!(!ws.adjust_width(-1));
    }

    #[test]
    fn resize_keeps_a_preset_that_cannot_grow() {
        let mut ws = workspace(&[A]);
        ws.set_width(Width::Full);
        assert!(!ws.adjust_width(1));
        assert_eq!(ws.columns[0].width, Width::Full);
    }

    #[derive(Debug, Clone, Copy)]
    enum Op {
        Open(Width),
        Close(PaneId),
        Focus(PaneId),
        FocusLeft,
        FocusRight,
        SetWidth(Width),
        CycleWidth,
        AdjustWidth(i16),
        SetView(u16),
    }

    const OPS: [Op; 18] = [
        Op::Open(Width::OneThird),
        Op::Open(Width::Half),
        Op::Open(Width::Full),
        Op::Open(Width::Cells(5)),
        Op::Close(PaneId(0)),
        Op::Close(PaneId(1)),
        Op::Close(PaneId(2)),
        Op::Focus(PaneId(0)),
        Op::Focus(PaneId(2)),
        Op::FocusLeft,
        Op::FocusRight,
        Op::SetWidth(Width::TwoThirds),
        Op::CycleWidth,
        Op::AdjustWidth(7),
        Op::AdjustWidth(-7),
        Op::SetView(1),
        Op::SetView(20),
        Op::SetView(81),
    ];

    /// Applies `op`, numbering opened panes from `next`.
    fn apply(ws: &mut Workspace, next: &mut u64, op: Op) {
        match op {
            Op::Open(width) => {
                assert!(ws.open(PaneId(*next), width));
                *next += 1;
            }
            Op::Close(pane) => _ = ws.close(pane),
            Op::Focus(pane) => _ = ws.focus(pane),
            Op::FocusLeft => _ = ws.focus_left(),
            Op::FocusRight => _ = ws.focus_right(),
            Op::SetWidth(width) => _ = ws.set_width(width),
            Op::CycleWidth => _ = ws.cycle_width(),
            Op::AdjustWidth(delta) => _ = ws.adjust_width(delta),
            Op::SetView(cols) => ws.set_view(cols, 24),
        }
    }

    fn check(before: &Workspace, after: &Workspace, history: &[Op]) {
        let view = i64::from(after.view_cols);
        assert_eq!(after.focused().is_none(), after.columns.is_empty());

        let focused: Vec<_> = after.columns().filter(|p| p.focused).collect();
        assert_eq!(
            focused.len(),
            usize::from(!after.columns.is_empty()),
            "{history:?}"
        );
        for p in &focused {
            assert_eq!(Some(p.pane), after.focused(), "{history:?}");
            let x = i64::from(p.x);
            assert!(x >= 0 && x + i64::from(p.cols) <= view, "{history:?}");
        }

        let strip: i64 = after.columns().map(|p| i64::from(p.cols) + 1).sum::<i64>() - 1;
        let end = (strip - view).max(0);
        assert!((0..=end).contains(&after.scroll), "{history:?}");

        if let Some(Op::Open(_) | Op::Close(_) | Op::Focus(_) | Op::FocusLeft | Op::FocusRight) =
            history.last()
        {
            for old in &before.columns {
                if let Some(new) = after.columns.iter().find(|c| c.pane == old.pane) {
                    assert_eq!(new.width, old.width, "{history:?}");
                }
            }
        }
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

    #[test]
    fn focus_is_empty_without_columns() {
        let mut ws = workspace(&[]);
        assert_eq!(ws.focused(), None);
        assert!(!ws.focus_left());
        assert!(!ws.focus_right());
        assert!(!ws.focus(A));
        assert!(!ws.close(A));
    }

    #[test]
    fn focus_follows_a_new_column_opened_to_the_right() {
        let mut ws = workspace(&[A, B]);
        assert!(ws.focus(A));
        assert!(ws.open(C, Width::Half));
        assert_eq!(order(&ws), [A, C, B]);
        assert_eq!(ws.focused(), Some(C));
    }

    #[test]
    fn focus_and_columns_ignore_a_duplicate_open() {
        let mut ws = workspace(&[A, B]);
        assert!(!ws.open(A, Width::Full));
        assert_eq!(order(&ws), [A, B]);
        assert_eq!(ws.focused(), Some(B));
    }

    #[test]
    fn focus_stops_at_the_ends() {
        let mut ws = workspace(&[A, B]);
        assert!(!ws.focus_right());
        assert!(ws.focus_left());
        assert!(!ws.focus_left());
        assert_eq!(ws.focused(), Some(A));
        assert!(ws.focus_right());
        assert_eq!(ws.focused(), Some(B));
        assert!(!ws.focus(B));
    }

    #[test]
    fn focus_returns_to_the_opener_when_a_new_pane_closes() {
        let mut ws = workspace(&[A, B]);
        ws.focus(A);
        ws.open(C, Width::Half);
        assert!(ws.close(C));
        assert_eq!(ws.focused(), Some(A));
    }

    #[test]
    fn focus_moves_to_the_new_first_column_or_nowhere() {
        let mut ws = workspace(&[A, B]);
        ws.focus(A);
        assert!(ws.close(A));
        assert_eq!(ws.focused(), Some(B));
        assert!(ws.close(B));
        assert_eq!(ws.focused(), None);
    }

    #[test]
    fn focus_stays_when_another_column_closes() {
        for closed in [A, C] {
            let mut ws = workspace(&[A, B, C]);
            ws.focus(B);
            assert!(ws.close(closed));
            assert_eq!(ws.focused(), Some(B));
        }
    }
}

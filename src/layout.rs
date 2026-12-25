//! Pure layout model: workspaces, each a horizontal strip of columns seen
//! through a viewport.

mod width;
mod workspaces;

pub use width::Width;
pub use workspaces::Workspaces;

/// Cells between neighbouring columns.
const SEPARATOR: i64 = 1;

/// Identifies a pane. The caller allocates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);

#[derive(Debug, Clone)]
struct Column {
    /// From top to bottom; never empty.
    panes: Vec<PaneId>,
    /// Index of the column's focused pane.
    focus: usize,
    width: Width,
}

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

/// The line between two panes of a stack, one row high.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Divider {
    /// Left edge in cells from the left of the view; may be negative.
    pub x: i32,
    pub y: u16,
    pub cols: u16,
}

/// Where a column stands in the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnMark {
    /// The pane focused within the column.
    pub pane: PaneId,
    pub focused: bool,
    /// Whether any of it lies in the view.
    pub visible: bool,
}

/// One strip of columns and the view onto it.
#[derive(Debug, Clone)]
pub struct Workspace {
    id: u64,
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
            id: 0,
            columns: Vec::new(),
            focus: 0,
            view_cols: cols.max(1),
            view_rows: rows.max(1),
            scroll: 0,
        }
    }

    /// Tells this workspace apart from the others of a `Workspaces`; 0 outside
    /// one.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Opens a column right of the focused one and focuses it. Returns `false`
    /// if `pane` is already open.
    pub fn open(&mut self, pane: PaneId, width: Width) -> bool {
        if self.index_of(pane).is_some() {
            return false;
        }
        self.insert(Column {
            panes: vec![pane],
            focus: 0,
            width,
        });
        true
    }

    /// Opens a pane below the focused one, in its column, and focuses it.
    /// Returns `false` if the workspace is empty, `pane` is already open, or
    /// some pane of the stack would be left without a row.
    pub fn open_below(&mut self, pane: PaneId) -> bool {
        if self.index_of(pane).is_some() {
            return false;
        }
        let rows = usize::from(self.view_rows);
        let Some(column) = self.columns.get_mut(self.focus) else {
            return false;
        };
        // One row for each pane and each divider, counting the new ones.
        if 2 * column.panes.len() + 1 > rows {
            return false;
        }
        column.focus += 1;
        column.panes.insert(column.focus, pane);
        true
    }

    /// Closes `pane`, and its column with it if it was the only one there.
    /// Closing a column's focused pane focuses the one above, or else the new
    /// first one; closing the focused column focuses its left neighbour, or
    /// else the new first column. Returns `false` if `pane` is unknown.
    pub fn close(&mut self, pane: PaneId) -> bool {
        let Some((at, row)) = self.position_of(pane) else {
            return false;
        };
        let column = &mut self.columns[at];
        if column.panes.len() > 1 {
            column.panes.remove(row);
            if row <= column.focus {
                column.focus = column.focus.saturating_sub(1);
            }
            return true;
        }
        self.take(at);
        true
    }

    /// Removes column `at`, which must exist, moving focus as `close` describes.
    fn take(&mut self, at: usize) -> Column {
        // Where the focused column is on screen, to keep it there if it survives.
        let screen_x = (at != self.focus).then(|| self.start_of(self.focus) - self.scroll);
        let column = self.columns.remove(at);
        if at <= self.focus {
            self.focus = self.focus.saturating_sub(1);
        }
        if let Some(screen_x) = screen_x {
            self.scroll = self.start_of(self.focus) - screen_x;
        }
        self.follow_focus();
        column
    }

    /// Puts `column` right of the focused one and focuses it.
    fn insert(&mut self, column: Column) {
        let at = if self.columns.is_empty() {
            0
        } else {
            self.focus + 1
        };
        self.columns.insert(at, column);
        self.focus = at;
        self.follow_focus();
    }

    /// Focuses `pane`. Returns `false` if it is unknown or already focused.
    pub fn focus(&mut self, pane: PaneId) -> bool {
        let Some((at, row)) = self.position_of(pane) else {
            return false;
        };
        let moved = self.focus_row(at, row);
        self.focus_index(at) || moved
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

    /// Focuses the pane above in the column, stopping at the first.
    pub fn focus_up(&mut self) -> bool {
        match self.columns.get(self.focus) {
            Some(column) if column.focus > 0 => self.focus_row(self.focus, column.focus - 1),
            _ => false,
        }
    }

    /// Focuses the pane below in the column, stopping at the last.
    pub fn focus_down(&mut self) -> bool {
        match self.columns.get(self.focus) {
            Some(column) => self.focus_row(self.focus, column.focus + 1),
            None => false,
        }
    }

    /// The focused pane, or `None` if the workspace is empty.
    pub fn focused(&self) -> Option<PaneId> {
        self.columns
            .get(self.focus)
            .map(|column| column.panes[column.focus])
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

    /// Every column from left to right.
    pub fn columns(&self) -> impl Iterator<Item = ColumnMark> {
        let view = i64::from(self.view_cols);
        self.spans().map(move |(at, x, cols)| ColumnMark {
            pane: self.columns[at].panes[self.columns[at].focus],
            focused: at == self.focus,
            visible: x < view && x + i64::from(cols) > 0,
        })
    }

    /// The columns holding a separator, relative to the view, from left to
    /// right, including those outside it.
    pub fn separators(&self) -> impl Iterator<Item = i32> {
        self.spans()
            .skip(1)
            .map(|(_, x, _)| saturate(x - SEPARATOR))
    }

    /// Every pane, column by column from the left and top to bottom, including
    /// those outside the view.
    pub fn panes(&self) -> impl Iterator<Item = Placement> {
        self.spans().flat_map(move |(at, x, cols)| {
            let column = &self.columns[at];
            let stack = self.stack(column);
            column.panes.iter().enumerate().map(move |(row, &pane)| {
                let (y, rows) = stack(row);
                Placement {
                    pane,
                    x: saturate(x),
                    y: saturate(y),
                    cols,
                    rows,
                    focused: at == self.focus && row == column.focus,
                }
            })
        })
    }

    /// The panes that overlap the view, in the same order.
    pub fn visible(&self) -> impl Iterator<Item = Placement> {
        let (cols, rows) = self.view();
        self.panes()
            .filter(move |placement| placement.overlaps(cols, rows))
    }

    /// The pane holding the cell at `col` and `row` of the view. `None` on a
    /// separator, a divider, or anywhere else without a pane.
    pub fn pane_at(&self, col: u16, row: u16) -> Option<Placement> {
        if col >= self.view_cols || row >= self.view_rows {
            return None;
        }
        let (col, row) = (i64::from(col), i64::from(row));
        self.panes().find(|placement| {
            let (x, y) = (i64::from(placement.x), i64::from(placement.y));
            (x..x + i64::from(placement.cols)).contains(&col)
                && (y..y + i64::from(placement.rows)).contains(&row)
        })
    }

    /// The dividers on the view's rows, in the order of the panes above them,
    /// including those beyond its sides.
    pub fn dividers(&self) -> impl Iterator<Item = Divider> {
        let view_rows = i64::from(self.view_rows);
        self.spans().flat_map(move |(at, x, cols)| {
            let column = &self.columns[at];
            let stack = self.stack(column);
            (0..column.panes.len() - 1)
                .map(move |row| {
                    let (y, rows) = stack(row);
                    y + i64::from(rows)
                })
                .filter(move |y| (0..view_rows).contains(y))
                .map(move |y| Divider {
                    x: saturate(x),
                    // Within `0..view_rows`, so it fits in `u16`.
                    y: y as u16,
                    cols,
                })
        })
    }

    /// Gives `(y, rows)` of each pane of `column`, by its index. Heights are as
    /// equal as they can be, spare rows going to the top. If not every pane can
    /// have a row, each gets one and the stack shifts to show the focused pane.
    fn stack(&self, column: &Column) -> impl Fn(usize) -> (i64, u16) + use<> {
        let view = i64::from(self.view_rows);
        let count = column.panes.len() as i64;
        // What the dividers leave for the panes.
        let free = (view - (count - 1)).max(count);
        let (rows, spare) = (free / count, free % count);
        // Above 0 only when the stack is taller than the view.
        let shift = (2 * column.focus as i64 - (view - 1)).max(0);
        let shift = if free + count - 1 > view { shift } else { 0 };
        move |index| {
            let index = index as i64;
            let y = index * (rows + 1) + index.min(spare) - shift;
            // At most `view_rows`, so it fits in `u16`.
            (y, (rows + i64::from(index < spare)) as u16)
        }
    }

    /// `(index, x, cols)` of every column, `x` being relative to the view.
    fn spans(&self) -> impl Iterator<Item = (usize, i64, u16)> {
        let mut start = 0;
        self.columns.iter().enumerate().map(move |(at, column)| {
            let cols = column.width.resolve(self.view_cols);
            let x = start - self.scroll;
            start += i64::from(cols) + SEPARATOR;
            (at, x, cols)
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

    /// Makes pane `row` the focused one of column `at`. The width stays, so the
    /// view does not move.
    fn focus_row(&mut self, at: usize, row: usize) -> bool {
        let column = &mut self.columns[at];
        if row >= column.panes.len() || row == column.focus {
            return false;
        }
        column.focus = row;
        true
    }

    fn index_of(&self, pane: PaneId) -> Option<usize> {
        self.position_of(pane).map(|(at, _)| at)
    }

    /// The column and row of `pane`.
    fn position_of(&self, pane: PaneId) -> Option<(usize, usize)> {
        self.columns.iter().enumerate().find_map(|(at, column)| {
            let row = column.panes.iter().position(|&id| id == pane)?;
            Some((at, row))
        })
    }
}

fn saturate(cells: i64) -> i32 {
    cells.clamp(i32::MIN.into(), i32::MAX.into()) as i32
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
        ws.columns.iter().flat_map(|c| c.panes.clone()).collect()
    }

    /// `(x, cols)` of every column.
    fn spans(ws: &Workspace) -> Vec<(i32, u16)> {
        ws.panes().map(|p| (p.x, p.cols)).collect()
    }

    fn shown(ws: &Workspace) -> Vec<PaneId> {
        ws.visible().map(|p| p.pane).collect()
    }

    #[test]
    fn columns_mark_the_focused_and_the_visible_ones() {
        let mut ws = workspace(&[A, B, C]);
        let marks: Vec<_> = ws.columns().map(|c| (c.focused, c.visible)).collect();
        assert_eq!(marks, [(false, false), (false, true), (true, true)]);
        ws.adjust_width(-1);
        let marks: Vec<_> = ws.columns().map(|c| (c.focused, c.visible)).collect();
        // `A` is partly in the view, which still counts.
        assert_eq!(marks, [(false, true), (false, true), (true, true)]);
        ws.set_width(Width::Full);
        let marks: Vec<_> = ws.columns().map(|c| (c.focused, c.visible)).collect();
        assert_eq!(marks, [(false, false), (false, false), (true, true)]);
    }

    #[test]
    fn each_column_mark_names_its_own_focused_pane() {
        let mut ws = workspace(&[A, B]);
        ws.open_below(C);
        let panes = |ws: &Workspace| ws.columns().map(|c| c.pane).collect::<Vec<_>>();
        assert_eq!(panes(&ws), [A, C]);
        // A column keeps its pane while another has the focus.
        ws.focus_up();
        ws.focus_left();
        assert_eq!(panes(&ws), [A, B]);
    }

    #[test]
    fn pane_at_finds_panes_but_not_the_lines_between_them() {
        let mut ws = workspace(&[A, B]);
        ws.open_below(C);
        let at = |col, row| ws.pane_at(col, row).map(|placement| placement.pane);
        assert_eq!(at(0, 0), Some(A));
        assert_eq!(at(38, 23), Some(A));
        // The separator and the divider.
        assert_eq!(at(39, 0), None);
        assert_eq!(at(40, 12), None);
        assert_eq!(at(40, 0), Some(B));
        assert_eq!(at(78, 23), Some(C));
        // Past the last column, and past the view.
        assert_eq!(at(79, 0), None);
        assert_eq!(at(80, 0), None);
        assert_eq!(at(0, 24), None);
    }

    #[test]
    fn view_is_empty_without_columns() {
        let ws = workspace(&[]);
        assert_eq!(ws.panes().count(), 0);
        assert_eq!(ws.visible().count(), 0);
    }

    #[test]
    fn view_fits_two_halves() {
        let ws = workspace(&[A, B]);
        assert_eq!(spans(&ws), [(0, 39), (40, 39)]);
        assert!(
            ws.panes()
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
        let x = |ws: &Workspace| ws.panes().find(|p| p.focused).map(|p| p.x);
        let before = x(&ws);
        assert!(ws.close(B));
        assert_eq!(x(&ws), before);
    }

    #[test]
    fn view_change_resolves_widths_again_and_follows_focus() {
        let mut ws = workspace(&[A, B, C]);
        ws.set_view(100, 30);
        assert_eq!(spans(&ws), [(-49, 49), (1, 49), (51, 49)]);
        assert!(ws.panes().all(|p| p.rows == 30));
        ws.set_view(0, 0);
        assert_eq!(spans(&ws), [(-4, 1), (-2, 1), (0, 1)]);
        assert_eq!(shown(&ws), [C]);
    }

    fn separators_of(ws: &Workspace) -> Vec<i32> {
        ws.separators().collect()
    }

    #[test]
    fn separators_sit_left_of_every_column_but_the_first() {
        assert_eq!(separators_of(&workspace(&[])), [] as [i32; 0]);
        assert_eq!(separators_of(&workspace(&[A])), [] as [i32; 0]);
        let mut ws = workspace(&[A, B]);
        assert_eq!(ws.view(), (80, 24));
        assert_eq!(separators_of(&ws), [39]);
        ws.set_view(0, 0);
        assert_eq!(ws.view(), (1, 1));
    }

    #[test]
    fn separators_outside_the_view_are_reported() {
        let mut ws = workspace(&[A, B, C]);
        // Scrolled by 39: the one left of B is at 0, the one left of C at 40.
        assert_eq!(separators_of(&ws), [0, 40]);
        ws.set_width(Width::Full);
        assert_eq!(separators_of(&ws), [-41, -1]);
        ws.focus(A);
        assert_eq!(separators_of(&ws), [39, 79]);
        ws.set_width(Width::Full);
        assert_eq!(separators_of(&ws), [80, 120]);
    }

    fn widths(ws: &Workspace) -> Vec<u16> {
        ws.panes().map(|p| p.cols).collect()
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

    /// `A`, `B` and `C` from top to bottom in one column, `C` focused.
    fn stacked(rows: u16) -> Workspace {
        let mut ws = Workspace::new(80, rows);
        assert!(ws.open(A, Width::Half));
        assert!(ws.open_below(B));
        assert!(ws.open_below(C));
        ws
    }

    /// `(y, rows)` of every pane.
    fn heights(ws: &Workspace) -> Vec<(i32, u16)> {
        ws.panes().map(|p| (p.y, p.rows)).collect()
    }

    fn divider_rows(ws: &Workspace) -> Vec<u16> {
        ws.dividers().map(|d| d.y).collect()
    }

    #[test]
    fn stack_shares_the_height_with_spare_rows_at_the_top() {
        let mut ws = stacked(24);
        assert_eq!(heights(&ws), [(0, 8), (9, 7), (17, 7)]);
        assert_eq!(divider_rows(&ws), [8, 16]);
        ws.set_view(80, 25);
        assert_eq!(heights(&ws), [(0, 8), (9, 8), (18, 7)]);
    }

    #[test]
    fn stack_opens_below_the_focused_pane() {
        let mut ws = workspace(&[A]);
        assert!(ws.open_below(B));
        assert!(ws.focus_up());
        assert!(ws.open_below(C));
        assert_eq!(order(&ws), [A, C, B]);
        assert_eq!(ws.focused(), Some(C));
    }

    #[test]
    fn stack_refuses_a_pane_it_has_no_room_for() {
        assert!(!workspace(&[]).open_below(A));
        let mut ws = stacked(5);
        assert_eq!(heights(&ws), [(0, 1), (2, 1), (4, 1)]);
        assert!(!ws.open_below(PaneId(4)));
        assert!(!ws.open_below(A));
        assert_eq!(order(&ws), [A, B, C]);
    }

    #[test]
    fn stack_shifts_to_show_the_focused_pane_when_the_view_is_too_short() {
        let mut ws = stacked(24);
        ws.set_view(80, 2);
        assert_eq!(heights(&ws), [(-3, 1), (-1, 1), (1, 1)]);
        assert_eq!(shown(&ws), [C]);
        assert_eq!(divider_rows(&ws), [0]);
        assert!(ws.focus_up());
        assert_eq!(heights(&ws), [(-1, 1), (1, 1), (3, 1)]);
        assert_eq!(shown(&ws), [B]);
    }

    #[test]
    fn stack_focus_stops_at_the_ends_and_is_remembered() {
        let mut ws = stacked(24);
        assert!(!ws.focus_down());
        assert!(ws.focus_up());
        assert!(ws.open(PaneId(4), Width::Half));
        assert!(!ws.focus_up());
        assert!(ws.focus_left());
        assert_eq!(ws.focused(), Some(B));
        assert!(ws.focus_up());
        assert!(!ws.focus_up());
        assert!(ws.focus(C));
        assert_eq!(ws.focused(), Some(C));
        assert!(!ws.focus(C));
    }

    #[test]
    fn stack_close_focuses_the_pane_above() {
        let mut ws = stacked(24);
        ws.focus(B);
        assert!(ws.close(B));
        assert_eq!(ws.focused(), Some(A));
        assert!(ws.close(A));
        assert_eq!(ws.focused(), Some(C));
        assert!(ws.close(C));
        assert_eq!(ws.focused(), None);
    }

    #[test]
    fn stack_close_of_another_pane_keeps_focus() {
        for closed in [A, C] {
            let mut ws = stacked(24);
            ws.focus(B);
            assert!(ws.close(closed));
            assert_eq!(ws.focused(), Some(B));
        }
    }

    #[test]
    fn stack_dividers_beyond_the_sides_are_reported() {
        let mut ws = stacked(24);
        ws.open(PaneId(4), Width::Full);
        let divider = |y| Divider {
            x: -40,
            y,
            cols: 39,
        };
        assert_eq!(ws.dividers().collect::<Vec<_>>(), [divider(8), divider(16)]);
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
        SetView(u16, u16),
        OpenBelow,
        FocusUp,
        FocusDown,
    }

    const OPS: [Op; 21] = [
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
        Op::SetView(1, 1),
        Op::SetView(20, 4),
        Op::SetView(81, 24),
        Op::OpenBelow,
        Op::FocusUp,
        Op::FocusDown,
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
            Op::SetView(cols, rows) => ws.set_view(cols, rows),
            Op::OpenBelow => {
                if ws.open_below(PaneId(*next)) {
                    *next += 1;
                }
            }
            Op::FocusUp => _ = ws.focus_up(),
            Op::FocusDown => _ = ws.focus_down(),
        }
    }

    /// The focused pane is in view, and every stack fills the height, or has
    /// one row per pane if it cannot.
    fn check_stacks(ws: &Workspace, history: &[Op]) {
        let view = i64::from(ws.view_rows);
        let panes: Vec<_> = ws.panes().collect();
        for p in panes.iter().filter(|p| p.focused) {
            let y = i64::from(p.y);
            assert!(y >= 0 && y + i64::from(p.rows) <= view, "{history:?}");
        }
        let mut rest = panes.as_slice();
        for column in &ws.columns {
            assert!(column.focus < column.panes.len(), "{history:?}");
            let (stack, others) = rest.split_at(column.panes.len());
            rest = others;
            for pair in stack.windows(2) {
                let below = pair[0].y + i32::from(pair[0].rows) + 1;
                assert_eq!(pair[1].y, below, "{history:?}");
                assert!(
                    (0..=1).contains(&(pair[0].rows - pair[1].rows)),
                    "{history:?}"
                );
            }
            let (first, last) = (stack[0], stack[stack.len() - 1]);
            if 2 * stack.len() as i64 - 1 <= view {
                let end = i64::from(last.y) + i64::from(last.rows);
                assert_eq!((first.y, end), (0, view), "{history:?}");
            } else {
                assert!(stack.iter().all(|p| p.rows == 1), "{history:?}");
            }
        }
    }

    fn check(before: &Workspace, after: &Workspace, history: &[Op]) {
        let view = i64::from(after.view_cols);
        assert_eq!(after.focused().is_none(), after.columns.is_empty());
        check_stacks(after, history);

        let focused: Vec<_> = after.panes().filter(|p| p.focused).collect();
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

        let strip: i64 = after.spans().map(|(_, _, cols)| i64::from(cols) + 1).sum();
        let end = (strip - 1 - view).max(0);
        assert!((0..=end).contains(&after.scroll), "{history:?}");

        // Only the width operations and a view change may resize other columns.
        let opens_or_focuses = matches!(
            history.last(),
            Some(
                Op::Open(_)
                    | Op::OpenBelow
                    | Op::Close(_)
                    | Op::Focus(_)
                    | Op::FocusLeft
                    | Op::FocusRight
                    | Op::FocusUp
                    | Op::FocusDown
            )
        );
        if !opens_or_focuses {
            return;
        }
        for old in &before.columns {
            let survivor = after
                .columns
                .iter()
                .find(|new| new.panes.iter().any(|pane| old.panes.contains(pane)));
            let Some(new) = survivor else {
                continue;
            };
            assert_eq!(new.width, old.width, "{history:?}");
            if new.panes == old.panes {
                let size = |ws: &Workspace, id: PaneId| {
                    ws.panes().find(|p| p.pane == id).map(|p| (p.cols, p.rows))
                };
                for &pane in &old.panes {
                    assert_eq!(size(after, pane), size(before, pane), "{history:?}");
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

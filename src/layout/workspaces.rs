//! A vertical list of workspaces, one of them active.

use super::{PaneId, Placement, Workspace};

/// The last workspace is always empty, and no other one is unless it is the
/// active one. Removing a workspace above the active one keeps it active.
/// Ids increase strictly from top to bottom.
#[derive(Debug, Clone)]
pub struct Workspaces {
    /// From top to bottom; never empty.
    list: Vec<Workspace>,
    active: usize,
    /// Id of the workspace left for the active one, while it is still listed.
    last: Option<u64>,
    /// Id of the next workspace to be made.
    next_id: u64,
}

impl Workspaces {
    /// One empty workspace. Sizes of 0 are raised to 1.
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            list: vec![Workspace::new(cols, rows)],
            active: 0,
            last: None,
            next_id: 1,
        }
    }

    /// The workspace on screen.
    pub fn active(&self) -> &Workspace {
        &self.list[self.active]
    }

    /// Every workspace from the top one down, the empty one at the bottom
    /// included.
    pub fn iter(&self) -> impl Iterator<Item = &Workspace> {
        self.list.iter()
    }

    /// The active workspace's index and how many there are. The empty one at
    /// the bottom counts only while it is active.
    pub fn position(&self) -> (usize, usize) {
        let below = self.list.len() - 1;
        (self.active, below.max(self.active + 1))
    }

    /// Whether no workspace has a pane.
    pub fn is_empty(&self) -> bool {
        self.list.iter().all(is_vacant)
    }

    /// Edits the active workspace with `f`. The caller keeps pane ids unique
    /// across workspaces.
    pub fn change<R>(&mut self, f: impl FnOnce(&mut Workspace) -> R) -> R {
        let result = f(&mut self.list[self.active]);
        self.tidy();
        result
    }

    /// Closes `pane` in whichever workspace has it, as `Workspace::close` does.
    /// Returns `false` if it is unknown.
    pub fn close(&mut self, pane: PaneId) -> bool {
        let closed = self.list.iter_mut().any(|workspace| workspace.close(pane));
        if closed {
            self.tidy();
        }
        closed
    }

    /// Changes the view size of every workspace, raising 0 to 1.
    pub fn set_view(&mut self, cols: u16, rows: u16) {
        for workspace in &mut self.list {
            workspace.set_view(cols, rows);
        }
    }

    /// The panes of every workspace, from the top one down. `focused` marks the
    /// focused pane of each workspace, not only of the active one.
    pub fn panes(&self) -> impl Iterator<Item = Placement> {
        self.list.iter().flat_map(Workspace::panes)
    }

    /// Switches to the workspace above, stopping at the first.
    pub fn switch_up(&mut self) -> bool {
        match self.active.checked_sub(1) {
            Some(at) => self.switch_to(at),
            None => false,
        }
    }

    /// Switches to the workspace below, stopping at the last.
    pub fn switch_down(&mut self) -> bool {
        self.switch_to(self.active + 1)
    }

    /// Switches to the workspace at position `at`, counting from 0 at the top.
    /// Returns `false` if there is none or it is already active.
    pub fn switch_to(&mut self, at: usize) -> bool {
        if at >= self.list.len() || at == self.active {
            return false;
        }
        self.last = Some(self.active().id);
        self.active = at;
        self.tidy();
        true
    }

    /// Switches back to the workspace switched or moved from. Returns `false`
    /// if there is none or it has been removed.
    pub fn switch_last(&mut self) -> bool {
        let at = self
            .list
            .iter()
            .position(|workspace| Some(workspace.id) == self.last);
        at.is_some_and(|at| self.switch_to(at))
    }

    /// Moves the focused pane to the workspace above, splitting its focused
    /// pane, and follows it. Returns `false` at the first workspace, if the
    /// active one is empty or if there is no room there.
    pub fn move_pane_up(&mut self) -> bool {
        match self.active.checked_sub(1) {
            Some(to) => self.move_pane(to),
            None => false,
        }
    }

    /// As `move_pane_up`, to the workspace below. A non-empty workspace always
    /// has one.
    pub fn move_pane_down(&mut self) -> bool {
        self.move_pane(self.active + 1)
    }

    fn move_pane(&mut self, to: usize) -> bool {
        let Some(pane) = self.active().focused() else {
            return false;
        };
        // Opened there first, so that a pane without room stays where it is.
        if !self.list.get_mut(to).is_some_and(|ws| ws.open(pane)) {
            return false;
        }
        self.list[self.active].close(pane);
        self.last = Some(self.active().id);
        self.active = to;
        self.tidy();
        true
    }

    /// Restores the invariants after the active workspace or a pane changed.
    fn tidy(&mut self) {
        if self.list.last().is_some_and(|last| !is_vacant(last)) {
            let (cols, rows) = self.active().view();
            let mut last = Workspace::new(cols, rows);
            last.id = self.next_id;
            self.next_id += 1;
            self.list.push(last);
        }
        // From the bottom, so that the indices still to visit stay valid.
        for at in (0..self.list.len() - 1).rev() {
            if at != self.active && is_vacant(&self.list[at]) {
                self.list.remove(at);
                if at < self.active {
                    self.active -= 1;
                }
            }
        }
        if self.list.iter().all(|ws| Some(ws.id) != self.last) {
            self.last = None;
        }
    }
}

fn is_vacant(workspace: &Workspace) -> bool {
    workspace.focused().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PaneId = PaneId(1);
    const B: PaneId = PaneId(2);
    const C: PaneId = PaneId(3);

    fn open(workspaces: &mut Workspaces, pane: PaneId) {
        assert!(workspaces.change(|ws| ws.open(pane)));
    }

    /// Each workspace's panes, from the top, and the active index.
    fn state(workspaces: &Workspaces) -> (Vec<Vec<PaneId>>, usize) {
        let list = workspaces
            .list
            .iter()
            .map(|ws| ws.panes().map(|p| p.pane).collect())
            .collect();
        (list, workspaces.active)
    }

    /// `A` in the first workspace and `B` in the second, which is active.
    fn two() -> Workspaces {
        let mut workspaces = Workspaces::new(80, 24);
        open(&mut workspaces, A);
        assert!(workspaces.switch_down());
        open(&mut workspaces, B);
        workspaces
    }

    #[test]
    fn opening_keeps_an_empty_workspace_last() {
        let mut workspaces = Workspaces::new(80, 24);
        assert!(workspaces.is_empty());
        assert_eq!(state(&workspaces), (vec![vec![]], 0));
        open(&mut workspaces, A);
        assert!(!workspaces.is_empty());
        assert_eq!(state(&workspaces), (vec![vec![A], vec![]], 0));
    }

    #[test]
    fn workspaces_are_yielded_from_the_top() {
        let workspaces = two();
        let panes: Vec<Vec<PaneId>> = workspaces
            .iter()
            .map(|ws| ws.panes().map(|p| p.pane).collect())
            .collect();
        assert_eq!(panes, [vec![A], vec![B], vec![]]);
    }

    #[test]
    fn position_counts_the_empty_workspace_only_while_active() {
        let mut workspaces = Workspaces::new(80, 24);
        assert_eq!(workspaces.position(), (0, 1));
        open(&mut workspaces, A);
        assert_eq!(workspaces.position(), (0, 1));
        assert!(workspaces.switch_down());
        assert_eq!(workspaces.position(), (1, 2));
    }

    #[test]
    fn switching_stops_at_the_ends() {
        let mut workspaces = two();
        assert!(workspaces.switch_down());
        assert!(!workspaces.switch_down());
        assert!(workspaces.switch_to(0));
        assert!(!workspaces.switch_up());
        assert!(!workspaces.switch_to(0));
        assert!(!workspaces.switch_to(3));
        assert_eq!(state(&workspaces), (vec![vec![A], vec![B], vec![]], 0));
    }

    #[test]
    fn an_emptied_workspace_stays_until_left() {
        let mut workspaces = two();
        assert!(workspaces.switch_up());
        assert!(workspaces.close(A));
        assert_eq!(state(&workspaces), (vec![vec![], vec![B], vec![]], 0));
        assert!(!workspaces.is_empty());
        assert!(workspaces.switch_down());
        assert_eq!(state(&workspaces), (vec![vec![B], vec![]], 0));
    }

    #[test]
    fn closing_above_keeps_the_active_workspace() {
        let mut workspaces = two();
        assert!(workspaces.close(A));
        assert_eq!(state(&workspaces), (vec![vec![B], vec![]], 0));
        assert!(!workspaces.close(A));
        assert!(workspaces.close(B));
        assert!(workspaces.is_empty());
    }

    #[test]
    fn a_view_change_reaches_every_workspace() {
        let mut workspaces = two();
        workspaces.set_view(100, 30);
        assert!(workspaces.panes().all(|p| (p.cols, p.rows) == (100, 30)));
        assert_eq!(workspaces.panes().count(), 2);
        assert!(workspaces.list.iter().all(|ws| ws.view() == (100, 30)));
        open(&mut workspaces, C);
        assert!(workspaces.switch_down());
        assert_eq!(workspaces.active().view(), (100, 30));
    }

    #[test]
    fn a_moved_pane_splits_the_focused_one_and_is_followed() {
        let mut workspaces = two();
        assert!(workspaces.switch_up());
        open(&mut workspaces, C);
        assert!(workspaces.change(Workspace::focus_left));
        assert!(workspaces.switch_down());
        assert!(workspaces.move_pane_up());
        // `B` split `A`, which is left of `C`.
        assert_eq!(state(&workspaces), (vec![vec![A, B, C], vec![]], 0));
        assert_eq!(workspaces.active().focused(), Some(B));
        assert!(!workspaces.move_pane_up());
    }

    #[test]
    fn a_moved_pane_goes_alone() {
        let mut workspaces = two();
        assert!(workspaces.change(|ws| ws.open_below(C)));
        assert!(workspaces.move_pane_up());
        assert_eq!(state(&workspaces), (vec![vec![A, C], vec![B], vec![]], 0));
        assert_eq!(workspaces.active().focused(), Some(C));
    }

    #[test]
    fn a_pane_without_room_stays_where_it_is() {
        let mut workspaces = two();
        workspaces.set_view(4, 2);
        let before = state(&workspaces);
        assert!(!workspaces.move_pane_up());
        assert_eq!(state(&workspaces), before);
    }

    #[test]
    fn a_lone_pane_moved_into_the_last_workspace_ends_up_where_it_was() {
        let mut workspaces = Workspaces::new(80, 24);
        assert!(!workspaces.move_pane_down());
        open(&mut workspaces, A);
        assert!(workspaces.move_pane_down());
        assert_eq!(state(&workspaces), (vec![vec![A], vec![]], 0));
        assert!(workspaces.switch_down());
        assert!(!workspaces.move_pane_down());
        assert!(!workspaces.move_pane_up());
    }

    #[test]
    fn a_workspace_keeps_its_id_when_one_above_is_removed() {
        let mut workspaces = two();
        let id = workspaces.active().id();
        assert_eq!(id, 1);
        assert!(workspaces.close(A));
        assert_eq!(workspaces.active, 0);
        assert_eq!(workspaces.active().id(), id);
        assert_eq!(workspaces.list[1].id(), 2);
    }

    #[test]
    fn a_lone_pane_moved_down_changes_the_active_id() {
        let mut workspaces = Workspaces::new(80, 24);
        open(&mut workspaces, A);
        assert_eq!(workspaces.active().id(), 0);
        assert!(workspaces.move_pane_down());
        assert_eq!(workspaces.active().id(), 1);
        assert_eq!(workspaces.list[1].id(), 2);
    }

    #[test]
    fn moving_a_pane_ends_the_zoom_of_both_workspaces() {
        for down in [false, true] {
            let mut workspaces = two();
            assert!(workspaces.switch_up());
            open(&mut workspaces, C);
            assert!(workspaces.change(Workspace::toggle_zoom));
            assert!(workspaces.switch_down());
            open(&mut workspaces, PaneId(4));
            open(&mut workspaces, PaneId(5));
            assert!(workspaces.change(Workspace::toggle_zoom));
            if down {
                assert!(workspaces.switch_up());
                assert!(workspaces.move_pane_down());
            } else {
                assert!(workspaces.move_pane_up());
            }
            assert!(workspaces.list.iter().all(|ws| !ws.is_zoomed()));
        }
    }

    #[test]
    fn switching_away_and_back_keeps_the_zoom() {
        let mut workspaces = two();
        open(&mut workspaces, C);
        assert!(workspaces.change(Workspace::toggle_zoom));
        assert!(workspaces.switch_up());
        assert!(!workspaces.active().is_zoomed());
        assert!(workspaces.switch_down());
        assert!(workspaces.active().is_zoomed());
    }

    #[test]
    fn switching_to_the_last_workspace_goes_there_and_back() {
        let mut workspaces = Workspaces::new(80, 24);
        open(&mut workspaces, A);
        assert!(!workspaces.switch_last());
        assert!(workspaces.switch_down());
        open(&mut workspaces, B);
        assert!(workspaces.switch_last());
        assert_eq!(workspaces.active, 0);
        assert!(workspaces.switch_last());
        assert_eq!(workspaces.active, 1);
    }

    #[test]
    fn the_last_workspace_is_followed_when_one_above_it_is_removed() {
        let mut workspaces = two();
        assert!(workspaces.switch_down());
        open(&mut workspaces, C);
        assert!(workspaces.switch_up());
        assert!(workspaces.close(A));
        assert!(workspaces.switch_last());
        assert_eq!(state(&workspaces), (vec![vec![B], vec![C], vec![]], 1));
    }

    #[test]
    fn an_emptied_last_workspace_is_forgotten() {
        let mut workspaces = two();
        assert!(workspaces.close(A));
        assert!(!workspaces.switch_last());
        let mut workspaces = two();
        assert!(workspaces.close(B));
        assert!(workspaces.switch_up());
        assert!(!workspaces.switch_last());
    }

    #[test]
    fn moving_a_pane_sets_the_last_workspace() {
        let mut workspaces = two();
        assert!(workspaces.change(|ws| ws.open_below(C)));
        assert!(workspaces.move_pane_up());
        assert!(workspaces.switch_last());
        assert_eq!(workspaces.active().focused(), Some(B));
    }

    #[derive(Debug, Clone, Copy)]
    enum Op {
        Open,
        OpenBelow,
        Close(PaneId),
        FocusLeft,
        SwitchUp,
        SwitchDown,
        SwitchTo(usize),
        SwitchLast,
        MoveUp,
        MoveDown,
        SetView(u16, u16),
    }

    const OPS: [Op; 14] = [
        Op::Open,
        Op::OpenBelow,
        Op::Close(PaneId(0)),
        Op::Close(PaneId(1)),
        Op::Close(PaneId(2)),
        Op::FocusLeft,
        Op::SwitchUp,
        Op::SwitchDown,
        Op::SwitchTo(2),
        Op::SwitchLast,
        Op::MoveUp,
        Op::MoveDown,
        Op::SetView(20, 4),
        Op::SetView(81, 24),
    ];

    /// Applies `op`, numbering opened panes from `next`.
    fn apply(workspaces: &mut Workspaces, next: &mut u64, op: Op) {
        let pane = PaneId(*next);
        match op {
            Op::Open => *next += u64::from(workspaces.change(|ws| ws.open(pane))),
            Op::OpenBelow => *next += u64::from(workspaces.change(|ws| ws.open_below(pane))),
            Op::Close(pane) => _ = workspaces.close(pane),
            Op::FocusLeft => _ = workspaces.change(Workspace::focus_left),
            Op::SwitchUp => _ = workspaces.switch_up(),
            Op::SwitchDown => _ = workspaces.switch_down(),
            Op::SwitchTo(at) => _ = workspaces.switch_to(at),
            Op::SwitchLast => _ = workspaces.switch_last(),
            Op::MoveUp => _ = workspaces.move_pane_up(),
            Op::MoveDown => _ = workspaces.move_pane_down(),
            Op::SetView(cols, rows) => workspaces.set_view(cols, rows),
        }
    }

    /// `(pane, cols, rows)` of every pane, by pane.
    fn sizes(workspaces: &Workspaces) -> Vec<(u64, u16, u16)> {
        let mut sizes: Vec<_> = workspaces
            .panes()
            .map(|p| (p.pane.0, p.cols, p.rows))
            .collect();
        sizes.sort_unstable();
        sizes
    }

    fn check(before: &Workspaces, after: &Workspaces, history: &[Op]) {
        assert!(after.active < after.list.len(), "{history:?}");
        assert!(after.list.last().is_some_and(is_vacant), "{history:?}");
        for (at, workspace) in after.list.iter().enumerate() {
            let spare = at + 1 < after.list.len() && at != after.active;
            assert!(!spare || !is_vacant(workspace), "{history:?}");
        }
        let view = after.active().view();
        assert!(after.list.iter().all(|ws| ws.view() == view), "{history:?}");
        let ascending = after.list.windows(2).all(|w| w[0].id() < w[1].id());
        assert!(ascending, "{history:?}");

        if let Some(last) = after.last {
            let at = after.list.iter().position(|ws| ws.id() == last);
            assert!(at.is_some_and(|at| at != after.active), "{history:?}");
        }

        let ids = |workspaces: &Workspaces| {
            sizes(workspaces)
                .into_iter()
                .map(|s| s.0)
                .collect::<Vec<_>>()
        };
        let mut expected = ids(before);
        match history.last() {
            Some(Op::Close(pane)) => expected.retain(|&id| id != pane.0),
            // At most one new pane, numbered above every other.
            Some(Op::Open | Op::OpenBelow) => {
                expected.extend(ids(after).into_iter().skip(expected.len()).take(1));
            }
            _ => {}
        }
        assert_eq!(ids(after), expected, "{history:?}");
        assert!(expected.windows(2).all(|w| w[0] < w[1]), "{history:?}");

        let switches = matches!(
            history.last(),
            Some(Op::SwitchUp | Op::SwitchDown | Op::SwitchTo(_) | Op::SwitchLast)
        );
        if switches {
            assert_eq!(sizes(after), sizes(before), "{history:?}");
        }
    }

    fn explore(workspaces: &Workspaces, next: u64, depth: usize, history: &mut Vec<Op>) {
        if depth == 0 {
            return;
        }
        for op in OPS {
            let (mut after, mut next) = (workspaces.clone(), next);
            history.push(op);
            apply(&mut after, &mut next, op);
            check(workspaces, &after, history);
            explore(&after, next, depth - 1, history);
            history.pop();
        }
    }

    #[test]
    fn invariants_hold_over_every_short_sequence() {
        explore(&Workspaces::new(80, 24), 0, 5, &mut Vec::new());
    }
}

//! Keeps what the next frame is drawn from, and draws it: the scene, the panes
//! and what the client was last sent. Panes are copied only when in view and
//! changed.

use std::collections::HashMap;
use std::mem;

use super::{Frame, Scene, compose, diff};
use crate::layout::PaneId;
use crate::term::{Screen, Scroll, Size, Snapshot};

struct Pane {
    screen: Box<dyn Screen>,
    snapshot: Snapshot,
    /// `snapshot` is behind `screen`.
    stale: bool,
}

#[derive(Default)]
pub struct Painter {
    scene: Scene,
    panes: HashMap<PaneId, Pane>,
    /// The frame the client's terminal shows.
    shown: Option<Frame>,
    /// Buffers for the next frame.
    spare: Frame,
}

impl Painter {
    pub fn open(&mut self, pane: PaneId, screen: Box<dyn Screen>) {
        let state = Pane {
            screen,
            snapshot: Snapshot::default(),
            stale: true,
        };
        self.panes.insert(pane, state);
    }

    pub fn close(&mut self, pane: PaneId) {
        self.panes.remove(&pane);
    }

    pub fn resize(&mut self, pane: PaneId, size: Size) {
        if let Some(pane) = self.panes.get_mut(&pane) {
            pane.screen.resize(size);
            pane.stale = true;
        }
    }

    pub fn scroll(&mut self, pane: PaneId, scroll: Scroll) {
        if let Some(pane) = self.panes.get_mut(&pane) {
            pane.screen.scroll(scroll);
            pane.stale = true;
        }
    }

    /// Notes that a pane changed. Returns whether it is in view.
    pub fn dirty(&mut self, pane: PaneId) -> bool {
        let Some(state) = self.panes.get_mut(&pane) else {
            return false;
        };
        state.stale = true;
        self.scene.panes.iter().any(|placed| placed.pane == pane)
    }

    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = scene;
    }

    /// Makes the next frame a full one.
    pub fn forget_frame(&mut self) {
        self.shown = None;
    }

    /// Appends what brings the client's terminal up to date.
    pub fn paint(&mut self, out: &mut Vec<u8>) {
        for placed in &self.scene.panes {
            if let Some(pane) = self.panes.get_mut(&placed.pane)
                && pane.stale
            {
                pane.screen.snapshot(&mut pane.snapshot);
                pane.stale = false;
            }
        }
        compose(
            &self.scene,
            |pane| self.panes.get(&pane).map(|pane| &pane.snapshot),
            &mut self.spare,
        );
        diff(self.shown.as_ref(), &self.spare, out);
        let previous = self.shown.replace(mem::take(&mut self.spare));
        self.spare = previous.unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::layout::Width;
    use crate::layout::Workspace;
    use crate::term::testing::Host;
    use crate::term::{Cell, Cursor};

    const VIEW: Size = Size { cols: 20, rows: 2 };

    /// Fills the screen with a letter and counts the copies. The letter is `x`
    /// in the first copy and `y` afterwards.
    struct Fake {
        size: Size,
        copies: Arc<AtomicUsize>,
    }

    impl Screen for Fake {
        fn snapshot(&mut self, into: &mut Snapshot) {
            let before = self.copies.fetch_add(1, Ordering::Relaxed);
            let cell = Cell {
                ch: if before == 0 { 'x' } else { 'y' },
                ..Cell::default()
            };
            let len = usize::from(self.size.cols) * usize::from(self.size.rows);
            into.size = self.size;
            into.cells.clear();
            into.cells.resize(len, cell);
            into.cursor = Some(Cursor { col: 0, row: 0 });
        }

        fn resize(&mut self, size: Size) {
            self.size = size;
        }

        fn scroll(&mut self, _: Scroll) {}
    }

    /// Three half-width panes, the first of them out of view.
    struct Rig {
        painter: Painter,
        ws: Workspace,
        copies: [Arc<AtomicUsize>; 3],
    }

    impl Rig {
        fn new() -> Self {
            let mut ws = Workspace::new(VIEW.cols, VIEW.rows);
            let mut painter = Painter::default();
            let copies: [Arc<AtomicUsize>; 3] = Default::default();
            for (id, copies) in copies.iter().enumerate() {
                let pane = PaneId(id as _);
                ws.open(pane, Width::Half);
                let screen = Fake {
                    size: Size { cols: 9, rows: 2 },
                    copies: copies.clone(),
                };
                painter.open(pane, Box::new(screen));
            }
            painter.set_scene(Scene::from(&ws));
            Self {
                painter,
                ws,
                copies,
            }
        }

        fn paint(&mut self) -> Vec<u8> {
            let mut out = Vec::new();
            self.painter.paint(&mut out);
            out
        }

        fn copies(&self) -> [usize; 3] {
            self.copies.each_ref().map(|n| n.load(Ordering::Relaxed))
        }
    }

    #[test]
    fn copies_only_what_is_in_view_and_stale() {
        let mut rig = Rig::new();
        assert!(!rig.paint().is_empty());
        assert_eq!(rig.copies(), [0, 1, 1]);
        assert!(rig.paint().is_empty());
        assert_eq!(rig.copies(), [0, 1, 1]);

        assert!(rig.painter.dirty(PaneId(2)));
        assert!(!rig.painter.dirty(PaneId(0)));
        rig.paint();
        assert_eq!(rig.copies(), [0, 1, 2]);

        rig.ws.focus_left();
        rig.ws.focus_left();
        rig.painter.set_scene(Scene::from(&rig.ws));
        rig.paint();
        assert_eq!(rig.copies(), [1, 1, 2]);
    }

    #[test]
    fn a_resized_pane_is_copied_again() {
        let mut rig = Rig::new();
        rig.paint();
        rig.painter.resize(PaneId(1), Size { cols: 4, rows: 2 });
        rig.paint();
        assert_eq!(rig.copies(), [0, 2, 1]);
    }

    #[test]
    fn a_scrolled_pane_is_copied_again() {
        let mut rig = Rig::new();
        rig.paint();
        rig.painter.scroll(PaneId(1), Scroll::LineUp);
        rig.paint();
        assert_eq!(rig.copies(), [0, 2, 1]);
    }

    #[test]
    fn a_forgotten_frame_is_sent_whole() {
        let mut rig = Rig::new();
        let first = rig.paint();
        rig.painter.forget_frame();
        assert_eq!(rig.paint(), first);
    }

    #[test]
    fn an_empty_workspace_is_blank_until_a_full_one_returns() {
        let mut rig = Rig::new();
        let mut host = Host::new(VIEW);
        host.feed(&rig.paint());
        assert!(host.snapshot().cursor.is_some());

        let empty = Workspace::new(VIEW.cols, VIEW.rows);
        rig.painter.set_scene(Scene::from(&empty));
        host.feed(&rig.paint());
        let blank = host.snapshot();
        assert!(blank.cells.iter().all(|cell| *cell == Cell::default()));
        assert_eq!(blank.cursor, None);

        assert!(!rig.painter.dirty(PaneId(2)));
        assert!(rig.paint().is_empty());
        assert_eq!(rig.copies(), [0, 1, 1]);

        rig.painter.set_scene(Scene::from(&rig.ws));
        host.feed(&rig.paint());
        assert_eq!(rig.copies(), [0, 1, 2]);
        let back = host.snapshot();
        assert!(back.cells.iter().any(|cell| cell.ch == 'y'));
        assert!(back.cursor.is_some());
    }

    #[test]
    fn unknown_and_closed_panes_are_ignored() {
        let mut rig = Rig::new();
        rig.painter.close(PaneId(2));
        rig.painter.resize(PaneId(2), VIEW);
        rig.painter.scroll(PaneId(2), Scroll::Top);
        rig.painter.close(PaneId(9));
        assert!(!rig.painter.dirty(PaneId(2)));
        rig.paint();
        assert_eq!(rig.copies(), [0, 1, 0]);
    }
}

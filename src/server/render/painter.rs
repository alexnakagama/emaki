//! Keeps what the next frame is drawn from, and draws it: the scene, the panes
//! and what the client was last sent. Panes are copied only when in view and
//! changed.

use std::collections::HashMap;
use std::mem;

use super::{Frame, Scene, compose, diff};
use crate::layout::PaneId;
use crate::term::{Color, Screen, Scroll, Size, Snapshot};

struct Pane {
    screen: Box<dyn Screen>,
    snapshot: Snapshot,
    /// `snapshot` is behind `screen`.
    stale: bool,
}

#[derive(Default)]
pub struct Painter {
    scene: Scene,
    /// Whether frames ask the client's terminal to report the mouse.
    mouse: bool,
    /// Marks what has the focus.
    accent: Color,
    panes: HashMap<PaneId, Pane>,
    /// The frame the client's terminal shows.
    shown: Option<Frame>,
    /// Buffers for the next frame.
    spare: Frame,
}

impl Painter {
    pub fn new(mouse: bool, accent: Color) -> Self {
        Self {
            mouse,
            accent,
            ..Self::default()
        }
    }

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

    pub fn search(&mut self, pane: PaneId, text: &str) {
        if let Some(pane) = self.panes.get_mut(&pane) {
            pane.screen.search(text);
            pane.stale = true;
        }
    }

    /// Notes that a pane changed. Returns whether it is in view.
    pub fn dirty(&mut self, pane: PaneId) -> bool {
        let Some(state) = self.panes.get_mut(&pane) else {
            return false;
        };
        state.stale = true;
        let Size { cols, rows } = self.scene.view;
        let mut panes = self.scene.panes.iter();
        panes.any(|placed| placed.pane == pane && placed.overlaps(cols, rows))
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
        let Size { cols, rows } = self.scene.view;
        let in_view = self.scene.panes.iter();
        for placed in in_view.filter(|placed| placed.overlaps(cols, rows)) {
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
            self.accent,
            &mut self.spare,
        );
        let modes = self
            .scene
            .panes
            .iter()
            .find(|placed| placed.focused)
            .and_then(|placed| self.panes.get(&placed.pane))
            .map(|pane| pane.snapshot.modes)
            .unwrap_or_default();
        self.spare.app_cursor = modes.app_cursor;
        self.spare.app_keypad = modes.app_keypad;
        self.spare.mouse = self.mouse;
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

        fn search(&mut self, _: &str) {}
    }

    /// A pane showing what a program wrote.
    struct Fed(Host);

    impl Screen for Fed {
        fn snapshot(&mut self, into: &mut Snapshot) {
            *into = self.0.snapshot();
        }

        fn resize(&mut self, _: Size) {}

        fn scroll(&mut self, _: Scroll) {}

        fn search(&mut self, _: &str) {}
    }

    /// Three panes side by side in a view too small for the last of them.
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
                ws.open(pane);
                let screen = Fake {
                    size: Size { cols: 9, rows: 2 },
                    copies: copies.clone(),
                };
                painter.open(pane, Box::new(screen));
            }
            ws.set_view(5, VIEW.rows);
            ws.focus(PaneId(1));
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
        assert_eq!(rig.copies(), [1, 1, 0]);
        assert!(rig.paint().is_empty());
        assert_eq!(rig.copies(), [1, 1, 0]);

        assert!(rig.painter.dirty(PaneId(1)));
        assert!(!rig.painter.dirty(PaneId(2)));
        rig.paint();
        assert_eq!(rig.copies(), [1, 2, 0]);

        rig.ws.set_view(8, VIEW.rows);
        rig.painter.set_scene(Scene::from(&rig.ws));
        rig.paint();
        assert_eq!(rig.copies(), [1, 2, 1]);
    }

    #[test]
    fn a_resized_pane_is_copied_again() {
        let mut rig = Rig::new();
        rig.paint();
        rig.painter.resize(PaneId(1), Size { cols: 4, rows: 2 });
        rig.paint();
        assert_eq!(rig.copies(), [1, 2, 0]);
    }

    #[test]
    fn a_scrolled_pane_is_copied_again() {
        let mut rig = Rig::new();
        rig.paint();
        rig.painter.scroll(PaneId(1), Scroll::LineUp);
        rig.paint();
        assert_eq!(rig.copies(), [1, 2, 0]);
    }

    #[test]
    fn a_forgotten_frame_is_sent_whole() {
        let mut rig = Rig::new();
        let first = rig.paint();
        rig.painter.forget_frame();
        assert_eq!(rig.paint(), first);
    }

    #[test]
    fn modes_follow_the_focused_pane() {
        let mut ws = Workspace::new(VIEW.cols, VIEW.rows);
        let mut painter = Painter::default();
        let modes = [&b"\x1b[?1h\x1b="[..], &b""[..]];
        for (id, modes) in modes.into_iter().enumerate() {
            let pane = PaneId(id as _);
            ws.open(pane);
            let mut program = Host::new(Size { cols: 9, rows: 2 });
            program.feed(modes);
            painter.open(pane, Box::new(Fed(program)));
        }
        let mut host = Host::new(VIEW);
        let mut show = |painter: &mut Painter, ws: &Workspace| {
            painter.set_scene(Scene::from(ws));
            let mut out = Vec::new();
            painter.paint(&mut out);
            host.feed(&out);
            let modes = host.snapshot().modes;
            (modes.app_cursor, modes.app_keypad, modes.bracketed_paste)
        };
        assert_eq!(show(&mut painter, &ws), (false, false, true));
        ws.focus_left();
        assert_eq!(show(&mut painter, &ws), (true, true, true));
        ws.focus_right();
        assert_eq!(show(&mut painter, &ws), (false, false, true));

        let empty = Workspace::new(VIEW.cols, VIEW.rows);
        ws.focus_left();
        show(&mut painter, &ws);
        assert_eq!(show(&mut painter, &empty), (false, false, true));

        // A new client's terminal has none of them on.
        show(&mut painter, &ws);
        painter.forget_frame();
        let mut out = Vec::new();
        painter.paint(&mut out);
        let mut fresh = Host::new(VIEW);
        fresh.feed(&out);
        let modes = fresh.snapshot().modes;
        assert!(modes.app_cursor && modes.app_keypad && modes.bracketed_paste);
    }

    #[test]
    fn frames_ask_for_the_mouse_only_if_set() {
        for mouse in [false, true] {
            let mut painter = Painter::new(mouse, Color::Default);
            let mut out = Vec::new();
            painter.paint(&mut out);
            let on = out.windows(8).any(|bytes| bytes == b"\x1b[?1002h");
            assert_eq!(on, mouse);
        }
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

        assert!(!rig.painter.dirty(PaneId(1)));
        assert!(rig.paint().is_empty());
        assert_eq!(rig.copies(), [1, 1, 0]);

        rig.painter.set_scene(Scene::from(&rig.ws));
        host.feed(&rig.paint());
        assert_eq!(rig.copies(), [1, 2, 0]);
        let back = host.snapshot();
        assert!(back.cells.iter().any(|cell| cell.ch == 'y'));
        assert!(back.cursor.is_some());
    }

    #[test]
    fn unknown_and_closed_panes_are_ignored() {
        let mut rig = Rig::new();
        rig.painter.close(PaneId(1));
        rig.painter.resize(PaneId(1), VIEW);
        rig.painter.scroll(PaneId(1), Scroll::Top);
        rig.painter.close(PaneId(9));
        assert!(!rig.painter.dirty(PaneId(1)));
        rig.paint();
        assert_eq!(rig.copies(), [1, 0, 0]);
    }
}

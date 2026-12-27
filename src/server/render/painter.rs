//! Keeps what the next frame is composed from, and composes it: the scene and
//! the panes. Panes are copied only when in view and changed. It slides the
//! panes when the workspace changes.

use std::collections::HashMap;
use std::mem;
use std::time::{Duration, Instant};

use super::compose::{draw_area, draw_overlays};
use super::slide::{Slide, blend};
use super::{Frame, Scene, Theme};
use crate::layout::PaneId;
use crate::term::{Highlight, Screen, Scroll, Size, Snapshot};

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
    theme: Theme,
    /// How long a slide takes; zero means none.
    animation: Duration,
    slide: Option<Slide>,
    /// What the slide is leaving: the pane area as it was composed last.
    leaving: Frame,
    /// The id of the workspace painted last, and its pane area as composed,
    /// without what lies over it. `None` until there is one.
    painted: Option<u64>,
    area: Frame,
    panes: HashMap<PaneId, Pane>,
    /// The frame composed last, and a buffer for sliding.
    frame: Frame,
    blended: Frame,
}

impl Painter {
    pub fn new(mouse: bool, theme: Theme, animation: Duration) -> Self {
        Self {
            mouse,
            theme,
            animation,
            ..Self::default()
        }
    }

    /// Applies new settings to what is drawn and to the open panes, all of
    /// which are copied again.
    pub fn configure(
        &mut self,
        mouse: bool,
        theme: Theme,
        animation: Duration,
        highlight: Highlight,
    ) {
        self.mouse = mouse;
        self.theme = theme;
        self.animation = animation;
        for pane in self.panes.values_mut() {
            pane.screen.set_highlight(highlight);
            pane.stale = true;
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

    /// Whether the next frame may differ with nothing else changing.
    pub fn sliding(&self) -> bool {
        self.slide.is_some()
    }

    /// Ends the slide, so that the next frame jumps to where things are.
    pub fn reset(&mut self) {
        self.slide = None;
        self.painted = None;
    }

    /// Composes what a client should see at `now`, at the size of the view.
    pub fn paint(&mut self, now: Instant) -> &Frame {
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
        draw_area(
            &self.scene,
            |pane| self.panes.get(&pane).map(|pane| &pane.snapshot),
            &self.theme,
            &mut self.frame,
        );
        self.slide_area(now);
        draw_overlays(&self.scene, &self.theme, &mut self.frame);
        let focused = self
            .scene
            .panes
            .iter()
            .find(|placed| placed.focused)
            .and_then(|placed| self.panes.get(&placed.pane))
            .map(|pane| &pane.snapshot);
        let modes = focused.map(|snapshot| snapshot.modes).unwrap_or_default();
        self.frame.cursor_style = focused.and_then(|snapshot| snapshot.cursor_style);
        self.frame.app_cursor = modes.app_cursor;
        self.frame.app_keypad = modes.app_keypad;
        self.frame.keyboard = if self.scene.legacy_keys {
            0
        } else {
            modes.keyboard
        };
        self.frame.mouse = self.mouse;
        &self.frame
    }

    /// Takes the new pane area in `frame` and turns it into what the slide shows
    /// at `now`, starting one if the workspace changed.
    fn slide_area(&mut self, now: Instant) {
        let workspace = self.scene.workspace;
        if let Some(painted) = self.painted.replace(workspace)
            && painted != workspace
        {
            // Ids increase downwards, so a higher one arrives from below.
            let rows = i32::from(self.frame.size.rows);
            let from = if workspace > painted { rows } else { -rows };
            mem::swap(&mut self.leaving, &mut self.area);
            self.slide = Slide::new(from, now, self.animation);
        }
        if let Some(slide) = self.slide {
            match slide.offset(now) {
                // A view of another size ends it.
                Some(offset) if self.leaving.size == self.frame.size => {
                    blend(&self.leaving, &self.frame, offset, &mut self.blended);
                    mem::swap(&mut self.frame, &mut self.blended);
                }
                _ => self.slide = None,
            }
        }
        self.area.size = self.frame.size;
        self.area.cells.clone_from(&self.frame.cells);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::layout::{Workspace, Workspaces};
    use crate::server::render::diff;
    use crate::server::render::{Bar, BarMode, BarWorkspace};
    use crate::term::testing::Host;
    use crate::term::{Cell, Cursor, CursorShape, CursorStyle};

    const VIEW: Size = Size { cols: 20, rows: 2 };
    const MS: Duration = Duration::from_millis(1);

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

        fn set_highlight(&mut self, _: Highlight) {}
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

        fn set_highlight(&mut self, _: Highlight) {}
    }

    /// What takes a terminal from `shown` to the frame painted at `now`.
    fn update(painter: &mut Painter, shown: &mut Option<Frame>, now: Instant) -> Vec<u8> {
        let frame = painter.paint(now);
        let mut out = Vec::new();
        diff(shown.as_ref(), frame, &mut out);
        *shown = Some(frame.clone());
        out
    }

    /// Three panes side by side in a view too small for the last of them.
    struct Rig {
        painter: Painter,
        ws: Workspace,
        copies: [Arc<AtomicUsize>; 3],
        shown: Option<Frame>,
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
                shown: None,
            }
        }

        fn paint(&mut self) -> Vec<u8> {
            update(&mut self.painter, &mut self.shown, Instant::now())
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
    fn modes_follow_the_focused_pane() {
        let mut ws = Workspace::new(VIEW.cols, VIEW.rows);
        let mut painter = Painter::default();
        let modes = [&b"\x1b[?1h\x1b=\x1b[6 q\x1b[>5u"[..], &b""[..]];
        for (id, modes) in modes.into_iter().enumerate() {
            let pane = PaneId(id as _);
            ws.open(pane);
            let mut program = Host::new(Size { cols: 9, rows: 2 });
            program.feed(modes);
            painter.open(pane, Box::new(Fed(program)));
        }
        let mut host = Host::new(VIEW);
        let mut shown = None;
        let mut show = |painter: &mut Painter, ws: &Workspace, legacy_keys| {
            painter.set_scene(Scene {
                legacy_keys,
                ..Scene::from(ws)
            });
            host.feed(&update(painter, &mut shown, Instant::now()));
            let got = host.snapshot();
            let modes = got.modes;
            let style = got.cursor_style;
            (
                modes.app_cursor,
                modes.app_keypad,
                modes.bracketed_paste,
                modes.keyboard,
                style,
            )
        };
        let bar = Some(CursorStyle {
            shape: CursorShape::Bar,
            blinking: false,
        });
        let plain = (false, false, true, 0, None);
        let asked = (true, true, true, 5, bar);
        assert_eq!(show(&mut painter, &ws, false), plain);
        ws.focus_left();
        assert_eq!(show(&mut painter, &ws, false), asked);
        // Only the protocol's flags give way to emaki reading the keys.
        assert_eq!(show(&mut painter, &ws, true), (true, true, true, 0, bar));
        assert_eq!(show(&mut painter, &ws, false), asked);
        ws.focus_right();
        assert_eq!(show(&mut painter, &ws, false), plain);

        let empty = Workspace::new(VIEW.cols, VIEW.rows);
        ws.focus_left();
        show(&mut painter, &ws, false);
        assert_eq!(show(&mut painter, &empty, false), plain);

        // A new client's terminal has none of them on.
        show(&mut painter, &ws, false);
        let mut fresh = Host::new(VIEW);
        fresh.feed(&update(&mut painter, &mut None, Instant::now()));
        let got = fresh.snapshot();
        let modes = got.modes;
        assert!(modes.app_cursor && modes.app_keypad && modes.bracketed_paste);
        assert_eq!((modes.keyboard, got.cursor_style), (5, bar));
    }

    #[test]
    fn new_settings_copy_every_pane_again() {
        let mut rig = Rig::new();
        rig.paint();
        let highlight = Highlight::default();
        let theme = Theme::default();
        rig.painter
            .configure(true, theme, Duration::ZERO, highlight);
        let out = rig.paint();
        assert!(out.windows(8).any(|bytes| bytes == b"\x1b[?1002h"));
        // The one out of view waits until it is shown.
        assert_eq!(rig.copies(), [2, 2, 0]);
    }

    #[test]
    fn frames_ask_for_the_mouse_only_if_set() {
        for mouse in [false, true] {
            let mut painter = Painter::new(mouse, Theme::default(), Duration::ZERO);
            let out = update(&mut painter, &mut None, Instant::now());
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

    /// Fills a pane of any size with one letter, and shows a cursor.
    struct Letter(char);

    impl Screen for Letter {
        fn snapshot(&mut self, into: &mut Snapshot) {
            let cell = Cell {
                ch: self.0,
                ..Cell::default()
            };
            into.size = VIEW4;
            into.cells.clear();
            into.cells.resize(20 * 4, cell);
            into.cursor = Some(Cursor { col: 0, row: 0 });
        }

        fn resize(&mut self, _: Size) {}

        fn scroll(&mut self, _: Scroll) {}

        fn search(&mut self, _: &str) {}

        fn set_highlight(&mut self, _: Highlight) {}
    }

    const VIEW4: Size = Size { cols: 20, rows: 4 };

    /// Workspaces of one pane each, full of `a`, `b` and `c` from the top, the
    /// first shown, with a bar. Slides take 100 ms.
    struct Stack {
        painter: Painter,
        all: Workspaces,
        host: Host,
        shown: Option<Frame>,
    }

    impl Stack {
        fn new() -> Self {
            let mut all = Workspaces::new(VIEW4.cols, VIEW4.rows);
            let mut painter = Painter::new(false, Theme::default(), 100 * MS);
            for (id, letter) in ['a', 'b', 'c'].into_iter().enumerate() {
                if id > 0 {
                    assert!(all.switch_down());
                }
                let pane = PaneId(id as _);
                all.change(|ws| ws.open(pane));
                painter.open(pane, Box::new(Letter(letter)));
            }
            assert!(all.switch_to(0));
            let mut stack = Self {
                painter,
                all,
                host: Host::new(Size { cols: 20, rows: 5 }),
                shown: None,
            };
            stack.set_scene();
            stack
        }

        fn set_scene(&mut self) {
            let mut scene = Scene::from(self.all.active());
            scene.bar = Some(Bar {
                session: None,
                workspaces: vec![BarWorkspace::default(); 3],
                active: self.all.position().0,
                panes: Vec::new(),
                hints: Vec::new(),
                mode: BarMode::Normal,
                help_key: None,
                zoomed: false,
            });
            self.painter.set_scene(scene);
        }

        fn switch_to(&mut self, at: usize) {
            assert!(self.all.switch_to(at));
            self.set_scene();
        }

        /// The first letter of each row of the pane area, after painting.
        fn paint(&mut self, now: Instant) -> String {
            let out = update(&mut self.painter, &mut self.shown, now);
            self.host.feed(&out);
            let cells = self.host.snapshot().cells;
            cells.chunks(20).take(4).map(|row| row[0].ch).collect()
        }

        fn cursor(&mut self) -> Option<Cursor> {
            self.host.snapshot().cursor
        }

        fn bar(&mut self) -> Vec<Cell> {
            self.host.snapshot().cells.split_off(20 * 4)
        }
    }

    #[test]
    fn slides_down_to_a_lower_workspace_and_up_to_a_higher() {
        let mut stack = Stack::new();
        let start = Instant::now();
        assert_eq!(stack.paint(start), "aaaa");
        assert!(!stack.painter.sliding());

        stack.switch_to(1);
        assert_eq!(stack.paint(start), "aaaa");
        assert!(stack.painter.sliding());
        // An eighth of the way is left at half of the time.
        assert_eq!(stack.paint(start + 50 * MS), "abbb");
        assert_eq!(stack.paint(start + 100 * MS), "bbbb");
        assert!(!stack.painter.sliding());

        let start = start + 200 * MS;
        stack.switch_to(0);
        assert_eq!(stack.paint(start), "bbbb");
        assert_eq!(stack.paint(start + 50 * MS), "aaab");
        assert_eq!(stack.paint(start + 100 * MS), "aaaa");
    }

    #[test]
    fn the_bar_stays_and_the_cursor_hides_until_the_end() {
        let mut stack = Stack::new();
        let start = Instant::now();
        stack.paint(start);
        assert!(stack.cursor().is_some());

        stack.switch_to(1);
        stack.paint(start);
        assert_eq!(stack.cursor(), None);
        let bar = stack.bar();
        stack.paint(start + 50 * MS);
        assert_eq!(stack.bar(), bar);
        assert_eq!(stack.cursor(), None);

        stack.paint(start + 100 * MS);
        assert_eq!(stack.bar(), bar);
        assert!(stack.cursor().is_some());
    }

    #[test]
    fn a_switch_undone_before_a_paint_does_not_slide() {
        let mut stack = Stack::new();
        let start = Instant::now();
        stack.paint(start);
        stack.switch_to(1);
        stack.switch_to(0);
        assert_eq!(stack.paint(start), "aaaa");
        assert!(!stack.painter.sliding());
    }

    #[test]
    fn a_switch_midway_starts_from_what_is_shown() {
        let mut stack = Stack::new();
        let start = Instant::now();
        stack.paint(start);
        stack.switch_to(1);
        stack.paint(start);
        assert_eq!(stack.paint(start + 20 * MS), "aabb");

        stack.switch_to(2);
        assert_eq!(stack.paint(start + 20 * MS), "aabb");
        assert_eq!(stack.paint(start + 70 * MS), "bccc");
        assert_eq!(stack.paint(start + 120 * MS), "cccc");
    }

    #[test]
    fn a_new_view_size_jumps() {
        let mut stack = Stack::new();
        let start = Instant::now();
        stack.paint(start);
        stack.switch_to(1);
        stack.paint(start);

        stack.all.set_view(20, 3);
        stack.set_scene();
        stack.paint(start + 10 * MS);
        assert!(!stack.painter.sliding());

        // Nor does a switch that comes with one.
        stack.all.set_view(20, 4);
        stack.switch_to(0);
        assert_eq!(stack.paint(start + 20 * MS), "aaaa");
        assert!(!stack.painter.sliding());
    }

    #[test]
    fn a_reset_jumps() {
        let mut stack = Stack::new();
        let start = Instant::now();
        stack.paint(start);
        stack.switch_to(1);
        stack.paint(start);
        stack.painter.reset();
        assert!(!stack.painter.sliding());
        assert_eq!(stack.paint(start), "bbbb");

        // A switch made with no frame to leave from does not slide either.
        stack.painter.reset();
        stack.switch_to(2);
        assert_eq!(stack.paint(start), "cccc");
        assert!(!stack.painter.sliding());
    }

    #[test]
    fn painting_twice_at_one_time_gives_equal_frames() {
        let mut stack = Stack::new();
        let start = Instant::now();
        stack.paint(start);
        stack.switch_to(1);
        stack.paint(start);
        for now in [start + 50 * MS, start + 100 * MS] {
            let first = stack.painter.paint(now).clone();
            assert_eq!(stack.painter.paint(now), &first);
        }
    }

    #[test]
    fn no_animation_jumps() {
        let mut stack = Stack::new();
        stack.painter.animation = Duration::ZERO;
        let start = Instant::now();
        stack.paint(start);
        stack.switch_to(1);
        assert_eq!(stack.paint(start), "bbbb");
        assert!(!stack.painter.sliding());
    }
}

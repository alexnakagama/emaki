//! Turns a layout and pane snapshots into frames. No sockets; composing,
//! diffing and pacing are pure.

mod bar;
mod compose;
mod diff;
mod help;
mod hint;
mod pacer;
mod painter;
mod prompt;
mod slide;
mod style;
mod worker;

pub use compose::compose;
pub use diff::diff;
pub use worker::{ClientId, ToClient};
pub(super) use worker::{RenderMsg, run};

use crate::layout::{Divider, Placement, Workspace};
use crate::server::core::{HelpLine, KeyHint};
use crate::term::{Cell, Cursor, Size};

/// What a frame shows, detached from the workspace so it can change threads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scene {
    pub view: Size,
    /// The id of the workspace shown.
    pub workspace: u64,
    /// The panes of the whole strip, column by column from the left and top to
    /// bottom, including those outside the view.
    pub panes: Vec<Placement>,
    /// Columns holding a separator, relative to the view; may be outside it.
    pub separators: Vec<i32>,
    /// The lines between stacked panes on the view's rows.
    pub dividers: Vec<Divider>,
    /// The status bar, or `None` when the view has no row for it.
    pub bar: Option<Bar>,
    /// The lines of the help, while it is open.
    pub help: Option<Vec<HelpLine>>,
    /// What an empty workspace says; no lines while it has a pane.
    pub hint: Vec<String>,
    /// The text at the search prompt, while it is open.
    pub prompt: Option<String>,
}

/// What the status bar says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    /// How many workspaces are listed.
    pub workspaces: usize,
    /// The index of the one shown, from 0.
    pub active: usize,
    /// The columns of its strip, from the left.
    pub columns: Vec<BarColumn>,
    /// The keys that work next, filled only after the prefix.
    pub hints: Vec<KeyHint>,
    pub mode: BarMode,
    /// The keys that open the help, if any do.
    pub help_key: Option<String>,
}

/// A column of the strip, as the status bar names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarColumn {
    /// Its focused pane's title, without control characters, or `shell`.
    pub name: String,
    pub focused: bool,
    /// Whether any of it is in view.
    pub visible: bool,
}

/// How the next key is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarMode {
    Normal,
    Prefix,
    Repeat,
    Scroll,
}

impl From<&Workspace> for Scene {
    fn from(workspace: &Workspace) -> Self {
        let (cols, rows) = workspace.view();
        Self {
            view: Size { cols, rows },
            workspace: workspace.id(),
            panes: workspace.panes().collect(),
            separators: workspace.separators().collect(),
            dividers: workspace.dividers().collect(),
            bar: None,
            help: None,
            hint: Vec::new(),
            prompt: None,
        }
    }
}

impl Scene {
    /// The scene moved `by` cells to the right, keeping only what is in view.
    /// The bar, the help, the hint and the prompt stay where they are.
    pub fn shifted(&self, by: i32) -> Scene {
        let Size { cols, rows } = self.view;
        let panes = self.panes.iter().map(|&pane| Placement {
            x: pane.x.saturating_add(by),
            ..pane
        });
        let separators = self.separators.iter().map(|x| x.saturating_add(by));
        let dividers = self.dividers.iter().map(|&divider| Divider {
            x: divider.x.saturating_add(by),
            ..divider
        });
        Scene {
            view: self.view,
            workspace: self.workspace,
            panes: panes.filter(|pane| pane.overlaps(cols, rows)).collect(),
            separators: separators
                .filter(|x| (0..i32::from(cols)).contains(x))
                .collect(),
            dividers: dividers
                .filter(|d| d.x < i32::from(cols) && d.x.saturating_add(d.cols.into()) > 0)
                .collect(),
            bar: self.bar.clone(),
            help: self.help.clone(),
            hint: self.hint.clone(),
            prompt: self.prompt.clone(),
        }
    }
}

/// One full screen, as the client's terminal should show it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Frame {
    pub size: Size,
    /// Row-major, `size.cols * size.rows` long.
    pub cells: Vec<Cell>,
    /// `None` while the cursor is hidden.
    pub cursor: Option<Cursor>,
    /// Whether the focused pane asked for application cursor keys.
    pub app_cursor: bool,
    /// Whether it asked for an application keypad.
    pub app_keypad: bool,
    /// Whether the client's terminal should report the mouse.
    pub mouse: bool,
}

impl Frame {
    /// A frame of blank cells with no cursor.
    pub fn blank(size: Size) -> Self {
        let len = usize::from(size.cols) * usize::from(size.rows);
        Self {
            size,
            cells: vec![Cell::default(); len],
            cursor: None,
            app_cursor: false,
            app_keypad: false,
            mouse: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{PaneId, Width};
    use crate::term::Color;
    use crate::term::testing::Host;

    #[test]
    fn scene_takes_what_is_in_view() {
        let mut ws = Workspace::new(80, 24);
        for pane in 1..=3 {
            ws.open(PaneId(pane), Width::Half);
        }
        let scene = Scene::from(&ws);
        assert_eq!(scene.view, Size { cols: 80, rows: 24 });
        assert_eq!(scene.panes.len(), 3);
        let shown = |scene: &Scene| scene.panes.iter().map(|p| p.pane.0).collect::<Vec<_>>();
        let still = scene.shifted(0);
        assert_eq!(shown(&still), [2, 3]);
        assert_eq!(still.separators, [0, 40]);
        let moved = scene.shifted(40);
        assert_eq!(shown(&moved), [1, 2]);
        assert_eq!(moved.separators, [40]);
        assert_eq!(shown(&scene.shifted(i32::MAX)), [] as [u64; 0]);
    }

    #[test]
    fn a_shifted_scene_keeps_the_bar_help_and_hint() {
        let mut scene = Scene::from(&Workspace::new(80, 24));
        assert_eq!((&scene.bar, &scene.help), (&None, &None));
        scene.bar = Some(Bar {
            workspaces: 1,
            active: 0,
            columns: Vec::new(),
            hints: Vec::new(),
            mode: BarMode::Normal,
            help_key: None,
        });
        scene.help = Some(Vec::new());
        scene.hint = vec!["Empty workspace".into()];
        let moved = scene.shifted(40);
        assert_eq!(
            (moved.bar, moved.help, moved.hint),
            (scene.bar, scene.help, scene.hint)
        );
    }

    #[test]
    fn scene_of_a_blank_frame() {
        let frame = Frame::blank(Size { cols: 3, rows: 2 });
        assert_eq!(frame.cells, vec![Cell::default(); 6]);
        assert_eq!(frame.cursor, None);
    }

    const VIEW: Size = Size { cols: 20, rows: 4 };

    /// A workspace, the programs in its panes and the terminal showing them.
    struct Rig {
        ws: Workspace,
        /// Indexed by pane id.
        panes: Vec<Host>,
        host: Host,
        shown: Option<Frame>,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                ws: Workspace::new(VIEW.cols, VIEW.rows),
                panes: Vec::new(),
                host: Host::new(VIEW),
                shown: None,
            }
        }

        fn open(&mut self, width: Width) {
            let id = PaneId(self.panes.len() as _);
            self.ws.open(id, width);
            self.start(id);
        }

        fn open_below(&mut self) {
            let id = PaneId(self.panes.len() as _);
            assert!(self.ws.open_below(id));
            self.start(id);
        }

        /// Runs a program in the new pane `id`, at the size it was given.
        fn start(&mut self, id: PaneId) {
            let placement = self.ws.visible().find(|p| p.pane == id).unwrap();
            self.panes.push(Host::new(Size {
                cols: placement.cols,
                rows: placement.rows,
            }));
        }

        /// Sends the changes to the terminal and checks what it shows.
        fn show(&mut self) {
            let snapshots: Vec<_> = self.panes.iter_mut().map(Host::snapshot).collect();
            let mut frame = Frame::default();
            compose(
                &Scene::from(&self.ws),
                |pane| snapshots.get(pane.0 as usize),
                Color::Indexed(2),
                &mut frame,
            );
            let mut bytes = Vec::new();
            diff(self.shown.as_ref(), &frame, &mut bytes);
            self.host.feed(&bytes);

            let got = self.host.snapshot();
            for (index, (got, want)) in got.cells.iter().zip(&frame.cells).enumerate() {
                let cols = usize::from(VIEW.cols);
                assert_eq!(got, want, "col {} row {}", index % cols, index / cols);
            }
            assert_eq!(got.cells.len(), frame.cells.len());
            assert_eq!(got.cursor, frame.cursor);
            self.shown = Some(frame);
        }
    }

    #[test]
    fn round_trip() {
        let mut rig = Rig::new();
        rig.show();
        rig.open(Width::Half);
        rig.panes[0].feed("\x1b[1;31mred\x1b[0m 漢字 e\u{301}\r\n".as_bytes());
        rig.panes[0].feed(b"\x1b[4:3;48;2;1;2;3mcurly\x1b[0m \x1b[7;38;5;200mx");
        rig.show();
        rig.open(Width::Half);
        rig.panes[1].feed("漢漢漢漢漢\r\n\x1b[44m wide 漢 \x1b[?25l".as_bytes());
        rig.show();
        // Scrolls, cutting panes and their wide characters.
        rig.open(Width::Half);
        rig.show();
        rig.panes[1].feed("\x1b[H ab漢\x1b[?25h".as_bytes());
        rig.show();
        // Stacks two panes, then moves the focus and so the green edges.
        rig.open_below();
        rig.panes[3].feed("low 漢\r\nx".as_bytes());
        rig.show();
        assert!(rig.ws.focus_up());
        rig.show();
        assert!(rig.ws.focus_down());
        rig.show();
    }

    #[test]
    fn round_trip_of_random_output() {
        const PIECES: [&str; 12] = [
            "a",
            " ",
            "漢",
            "字",
            "é",
            "e\u{301}",
            "\x1b[0m",
            "\x1b[32;2m",
            "\x1b[3;9;100m",
            "\r\n",
            "\x1b[2;3H",
            "\x1b[K",
        ];
        let mut seed = 1_u32;
        let mut random = move |below: usize| {
            // A linear congruential generator, so failures repeat.
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % below
        };
        let mut rig = Rig::new();
        for _ in 0..3 {
            rig.open(Width::Half);
        }
        for _ in 0..500 {
            let pane = random(rig.panes.len());
            for _ in 0..random(12) {
                rig.panes[pane].feed(PIECES[random(PIECES.len())].as_bytes());
            }
            rig.show();
        }
    }
}

//! Turns a layout and pane snapshots into frames. No sockets; composing,
//! diffing and pacing are pure.

mod bar;
mod compose;
mod diff;
mod help;
mod hint;
mod link;
mod notice;
mod pacer;
mod painter;
mod prompt;
mod slide;
mod style;
mod theme;
mod upload;
mod viewer;
mod worker;

pub(super) use bar::{BarTarget, bar_target};
pub use compose::compose;
pub use diff::diff;
pub use theme::Theme;
pub use worker::{ClientId, ToClient};
pub(super) use worker::{RenderMsg, run};

use crate::layout::{Line, PaneId, Placement, Workspace};
use crate::server::core::{HelpLine, KeyHint};
use crate::term::{Cell, Cursor, CursorStyle, Size};

/// What a frame shows, detached from the workspace so it can change threads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scene {
    pub view: Size,
    /// The id of the workspace shown.
    pub workspace: u64,
    /// The panes on screen, left before right and top before bottom: the zoomed
    /// one alone, or else every pane, including those outside a view too small
    /// for them.
    pub panes: Vec<Placement>,
    /// The borders between panes, relative to the view; may be outside it.
    pub lines: Vec<Line>,
    /// The status bar, or `None` when the view has no row for it.
    pub bar: Option<Bar>,
    /// The lines of the help, while it is open.
    pub help: Option<Vec<HelpLine>>,
    /// What an empty workspace says; no lines while it has a pane.
    pub hint: Vec<String>,
    /// The open prompt, if any.
    pub prompt: Option<Prompt>,
    /// The lines of a message for the user; none for no message.
    pub notice: Vec<String>,
    /// Whether keys must arrive in their legacy form, as emaki reads them
    /// itself.
    pub legacy_keys: bool,
}

/// A line of text being typed, and what it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub label: &'static str,
    pub text: String,
}

/// What the status bar says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    /// The session's name, listed first, or `None` to leave it out.
    pub session: Option<String>,
    /// The workspaces listed, top to bottom.
    pub workspaces: Vec<BarWorkspace>,
    /// The index of the one shown, from 0.
    pub active: usize,
    /// Its panes, in the order of the layout.
    pub panes: Vec<BarPane>,
    /// The keys that work next, filled only after the prefix.
    pub hints: Vec<KeyHint>,
    pub mode: BarMode,
    /// The keys that open the help, if any do.
    pub help_key: Option<String>,
    /// Whether the focused pane fills the view, hiding the others.
    pub zoomed: bool,
}

/// A workspace, as the status bar lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BarWorkspace {
    /// The name it was given, if any.
    pub name: Option<String>,
    pub mark: Option<Mark>,
}

/// A pane, as the status bar names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarPane {
    pub pane: PaneId,
    /// Its title, without control characters, or `shell`.
    pub name: String,
    pub focused: bool,
    pub mark: Option<Mark>,
}

/// What happened in a pane while it was out of sight. A bell outranks activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Activity,
    Bell,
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
            panes: workspace.visible().collect(),
            lines: workspace.lines().collect(),
            bar: None,
            help: None,
            hint: Vec::new(),
            prompt: None,
            notice: Vec::new(),
            legacy_keys: false,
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
    /// The cursor style the focused pane asked for, or `None` for the host's
    /// default.
    pub cursor_style: Option<CursorStyle>,
    /// Whether the focused pane asked for application cursor keys.
    pub app_cursor: bool,
    /// Whether it asked for an application keypad.
    pub app_keypad: bool,
    /// The kitty keyboard protocol's flags it asked for.
    pub keyboard: u8,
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
            cursor_style: None,
            app_cursor: false,
            app_keypad: false,
            keyboard: 0,
            mouse: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::PaneId;
    use crate::term::testing::Host;

    #[test]
    fn scene_takes_every_pane() {
        let mut ws = Workspace::new(80, 24);
        for pane in 1..=3 {
            ws.open(PaneId(pane));
        }
        let scene = Scene::from(&ws);
        assert_eq!(scene.view, Size { cols: 80, rows: 24 });
        assert_eq!(scene.panes.len(), 3);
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

        fn open(&mut self) {
            let id = PaneId(self.panes.len() as _);
            self.ws.open(id);
            self.start(id);
        }

        fn open_below(&mut self) {
            let id = PaneId(self.panes.len() as _);
            assert!(self.ws.open_below(id));
            self.start(id);
        }

        /// Runs a program in the new pane `id`, at the size it was given.
        fn start(&mut self, id: PaneId) {
            let placement = self.ws.panes().find(|p| p.pane == id).unwrap();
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
                &Theme::default(),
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
        rig.open();
        rig.panes[0].feed("\x1b[1;31mred\x1b[0m 漢字 e\u{301}\r\n".as_bytes());
        rig.panes[0].feed(b"\x1b[4:3;48;2;1;2;3mcurly\x1b[0m \x1b[7;38;5;200mx");
        rig.show();
        rig.open();
        rig.panes[1].feed("漢漢漢漢漢\r\n\x1b[44m wide 漢 \x1b[?25l".as_bytes());
        rig.show();
        // Scrolls, cutting panes and their wide characters.
        rig.open();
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
            rig.open();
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

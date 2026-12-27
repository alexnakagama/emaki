//! The session: what client input and pane exits do to the panes. Pure: it
//! returns [`Effect`]s for others to carry out.

mod bindings;
mod keys;
mod kitty;
mod mouse;

use std::collections::{HashMap, HashSet};
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;
use std::time::Duration;

pub use bindings::{Bindings, Command, HelpLine, Key, KeyHint, Program};
use keys::{Action, Keys, Rename};
use mouse::{Kind, Mouse};

use crate::layout::{Border, PaneId, Placement, Workspace, Workspaces};
use crate::server::render::{
    Bar, BarMode, BarPane, BarTarget, BarWorkspace, Mark, Prompt, Scene, Theme, bar_target,
};
use crate::term::{MouseModes, Paste, Reports, Scroll, Size};

/// What the user can choose about a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub bindings: Bindings,
    /// Cells a column grows or shrinks by at a time.
    pub resize_step: u8,
    /// Whether the client's terminal reports the mouse to us.
    pub mouse: bool,
    /// The colours of what is drawn around the panes.
    pub theme: Theme,
    /// Whether the bottom row shows the status bar.
    pub status_bar: bool,
    /// How long switching workspaces slides. Zero jumps.
    pub animation: Duration,
    /// Whether a pane's bell rings the client's terminal.
    pub bell: bool,
    /// Whether output out of sight is marked in the bar.
    pub activity: bool,
    /// The session's name, shown in the bar. `None` for the default one.
    pub session: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bindings: Bindings::default(),
            resize_step: 5,
            mouse: true,
            theme: Theme::default(),
            status_bar: true,
            animation: Duration::from_millis(150),
            bell: true,
            activity: true,
            session: None,
        }
    }
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Bytes read from the client's terminal.
    Input(Vec<u8>),
    /// Another client became the active one, with a terminal of this size.
    Attach(Size),
    /// The client's terminal has this size now.
    Resize(Size),
    /// The pane's program ended, or could not be started.
    PaneExited(PaneId),
    /// The program of a pane to be kept ended, with this status if known.
    PaneEnded(PaneId, Option<ExitStatus>),
    /// What the pane's program wants of the mouse changed.
    PaneMouse(PaneId, MouseModes),
    /// The pane's program set its title, or reset it with `None`.
    PaneTitle(PaneId, Option<String>),
    /// The pane's program rang the bell.
    PaneBell(PaneId),
    /// A watched pane printed something.
    PaneActivity(PaneId),
    /// Whether any client's terminal has the focus.
    HostFocus(bool),
    /// The configuration file was read again, or why it could not be.
    Reloaded(Result<Box<Settings>, String>),
    /// Why a pane opened by a key could not be started.
    SpawnFailed(String),
    /// Why the program of a finished pane could not be run again.
    RerunFailed(PaneId, String),
    /// A command from outside the session, not typed at it.
    Run(Command),
}

/// Something to be done, in the order returned.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "effects are few and soon carried out, so a scene is not boxed"
)]
pub enum Effect {
    Spawn {
        pane: PaneId,
        size: Size,
        /// The pane that was focused, whose directory the new one starts in.
        from: Option<PaneId>,
        /// What to run in place of the shell, with its arguments.
        program: Option<Vec<String>>,
        /// Whether the pane stays after the program ends.
        keep: bool,
    },
    Write {
        pane: PaneId,
        bytes: Vec<u8>,
    },
    /// Sends a piece of pasted text, which the pane may have to mark.
    Paste {
        pane: PaneId,
        part: Paste,
    },
    Resize {
        pane: PaneId,
        size: Size,
    },
    Close(PaneId),
    /// Runs the program of a finished kept pane again, on a new screen.
    Rerun {
        pane: PaneId,
        size: Size,
    },
    /// Moves through the pane's history.
    Scroll {
        pane: PaneId,
        scroll: Scroll,
    },
    /// Looks for `text` in the pane's history.
    Search {
        pane: PaneId,
        text: String,
    },
    /// Rings the client's terminal.
    Bell,
    /// Asks for the pane's next output to be reported.
    Watch(PaneId),
    /// Says that the pane gained or lost the focus.
    Focus {
        pane: PaneId,
        focused: bool,
    },
    Draw(Scene),
    Detach,
    /// Asks for the configuration file to be read again.
    Reload,
    /// The last pane is gone.
    Exit,
}

#[derive(Debug, Clone)]
pub struct State {
    workspaces: Workspaces,
    keys: Keys,
    resize_step: u8,
    /// The id of the next pane to open.
    next: u64,
    /// The scene last sent to be drawn.
    scene: Scene,
    /// The panes whose programs have said something about the mouse.
    mouse: HashMap<PaneId, MouseModes>,
    /// The titles programs have set, safe to draw.
    titles: HashMap<PaneId, String>,
    /// The names the user gave, which show in place of titles.
    pane_names: HashMap<PaneId, String>,
    /// The panes kept after their programs ended, with how each did.
    ended: HashMap<PaneId, String>,
    /// Those of workspaces, by [`Workspace::id`].
    workspace_names: HashMap<u64, String>,
    /// What the button now held down is doing.
    grab: Option<Grab>,
    /// The session's name, if the bar is to show it.
    session: Option<String>,
    /// Whether the status bar was asked for.
    status_bar: bool,
    /// Whether the client's view has a row for it.
    barred: bool,
    /// The lines of the help, and the keys that open it.
    help: Vec<HelpLine>,
    help_key: Option<String>,
    /// The keys that run a finished program again.
    rerun_key: Option<String>,
    /// The hints after the prefix, and what an empty workspace says.
    hints: Vec<KeyHint>,
    empty_hint: Vec<String>,
    /// What happened in panes and has not been seen.
    marks: HashMap<PaneId, Mark>,
    /// The panes that were off screen after the last event.
    hidden: HashSet<PaneId>,
    /// Whether a bell is passed on to the client's terminal.
    bell: bool,
    /// Whether panes going out of sight are watched.
    activity: bool,
    /// Whether a client's terminal has the focus.
    host_focused: bool,
    /// The pane last said to have the focus.
    told_focus: Option<PaneId>,
    /// The size of the client's view, the bar's row included.
    size: Size,
    /// The lines of the message shown until the next input.
    notice: Vec<String>,
}

/// Characters of a title or a name that are kept.
const TITLE_LIMIT: usize = 256;

/// Lines of history, or arrow keys, that one step of the wheel moves.
const WHEEL_LINES: u8 = 3;

/// What a press started, which lasts until the release.
#[derive(Debug, Clone, Copy)]
enum Grab {
    /// The pane's program is told of the drag and the release.
    Report(PaneId),
    /// Dragging selects text in the pane.
    Select {
        pane: PaneId,
        /// The cell of the pane that was pressed.
        from: (u16, u16),
        /// `None` until the first drag, then whether the pane showed live
        /// output before it.
        live: Option<bool>,
    },
    /// Dragging moves the line between two panes.
    Border(Border),
}

impl State {
    /// A session with one pane, and the effects that start it.
    pub fn new(size: Size, settings: Settings) -> (Self, Vec<Effect>) {
        let barred = barred(settings.status_bar, size);
        let area = pane_area(size, barred);
        let mut state = Self {
            workspaces: Workspaces::new(area.cols, area.rows),
            session: settings.session,
            status_bar: settings.status_bar,
            barred,
            help: settings.bindings.help(),
            help_key: settings.bindings.help_key(),
            rerun_key: settings.bindings.rerun_key(),
            hints: settings.bindings.hints(),
            empty_hint: settings.bindings.empty_hint(),
            keys: Keys::new(settings.bindings),
            resize_step: settings.resize_step,
            next: 0,
            scene: Scene::default(),
            mouse: HashMap::new(),
            titles: HashMap::new(),
            pane_names: HashMap::new(),
            ended: HashMap::new(),
            workspace_names: HashMap::new(),
            grab: None,
            marks: HashMap::new(),
            hidden: HashSet::new(),
            bell: settings.bell,
            activity: settings.activity,
            host_focused: false,
            told_focus: None,
            size,
            notice: Vec::new(),
        };
        let mut effects = Vec::new();
        state.open(&mut effects, Workspace::open);
        state.draw(&mut effects);
        (state, effects)
    }

    /// Whether more input is needed to end a paste or a mouse report, which
    /// input from another client must not get into.
    pub fn mid_input(&self) -> bool {
        self.keys.mid_input()
    }

    /// Opens a pane with `open`, splitting the focused one, if it has room.
    fn open(&mut self, effects: &mut Vec<Effect>, open: fn(&mut Workspace, PaneId) -> bool) {
        let pane = PaneId(self.next);
        let from = self.workspaces.active().focused();
        self.resize(effects, |workspaces| {
            workspaces.change(|workspace| open(workspace, pane));
        });
        if let Some((pane, size)) = sizes(&self.workspaces).find(|&(id, _)| id == pane) {
            self.next += 1;
            effects.push(Effect::Spawn {
                pane,
                size,
                from,
                program: None,
                keep: false,
            });
        }
    }

    /// Opens a pane for a program key.
    fn launch(&mut self, effects: &mut Vec<Effect>, launched: Program) {
        let before = effects.len();
        self.run(effects, launched.open);
        for effect in &mut effects[before..] {
            if let Effect::Spawn { program, keep, .. } = effect {
                *program = Some(launched.argv.clone());
                *keep = launched.keep;
            }
        }
    }

    fn run(&mut self, effects: &mut Vec<Effect>, command: Command) {
        let step = i16::from(self.resize_step);
        match command {
            Command::Open => self.open(effects, Workspace::open),
            Command::OpenRight => self.open(effects, Workspace::open_right),
            Command::OpenBelow => self.open(effects, Workspace::open_below),
            Command::Close => {
                if let Some(pane) = self.workspaces.active().focused() {
                    effects.push(Effect::Close(pane));
                    self.close(effects, pane);
                }
            }
            Command::Rerun => self.rerun(effects),
            // Moving the focus ends a zoom, which gives that pane its size back.
            Command::FocusLeft => self.change(effects, Workspace::focus_left),
            Command::FocusRight => self.change(effects, Workspace::focus_right),
            Command::FocusUp => self.change(effects, Workspace::focus_up),
            Command::FocusDown => self.change(effects, Workspace::focus_down),
            Command::Zoom => self.change(effects, Workspace::toggle_zoom),
            Command::LastPane => self.change(effects, Workspace::focus_last),
            Command::SwapPrevious => self.change(effects, Workspace::swap_previous),
            Command::SwapNext => self.change(effects, Workspace::swap_next),
            Command::Equalize => self.change(effects, Workspace::equalize),
            // Switching changes no pane's size.
            Command::WorkspaceUp => _ = self.workspaces.switch_up(),
            Command::WorkspaceDown => _ = self.workspaces.switch_down(),
            Command::Workspace(at) => _ = self.workspaces.switch_to(at),
            Command::LastWorkspace => _ = self.workspaces.switch_last(),
            Command::MovePaneUp => self.resize(effects, |workspaces| {
                workspaces.move_pane_up();
            }),
            Command::MovePaneDown => self.resize(effects, |workspaces| {
                workspaces.move_pane_down();
            }),
            Command::Shrink => self.adjust(effects, Workspace::adjust_width, -step),
            Command::Grow => self.adjust(effects, Workspace::adjust_width, step),
            Command::ShrinkHeight => self.adjust(effects, Workspace::adjust_height, -step),
            Command::GrowHeight => self.adjust(effects, Workspace::adjust_height, step),
            Command::Detach => effects.push(Effect::Detach),
            // Showing the help is a mode of the keys, not a change to the state.
            Command::Help => {}
            Command::Reload => effects.push(Effect::Reload),
            // `Keys` opens the prompt.
            Command::RenamePane | Command::RenameWorkspace => {}
            Command::Scroll(scroll) => {
                // The view a selection was being dragged over is gone.
                if matches!(scroll, Scroll::Stop | Scroll::Copy)
                    && matches!(self.grab, Some(Grab::Select { .. }))
                {
                    self.grab = None;
                }
                if let Some(pane) = self.workspaces.active().focused() {
                    effects.push(Effect::Scroll { pane, scroll });
                }
            }
        }
    }

    /// Runs a command no key was typed for, so the keys may be in a mode that
    /// is about the pane it takes the focus from.
    fn run_unasked(&mut self, effects: &mut Vec<Effect>, command: Command) {
        let focused = self.workspaces.active().focused();
        self.run(effects, command);
        if self.workspaces.active().focused() == focused {
            return;
        }
        // As `leave_history` does, unless the command closed the pane.
        if self.keys.scrolling()
            && let Some(pane) = focused
            && self.workspaces.panes().any(|at| at.pane == pane)
        {
            let scroll = Scroll::Stop;
            effects.push(Effect::Scroll { pane, scroll });
        }
        // Its release must not act on the view of the pane focused now.
        if matches!(self.grab, Some(Grab::Select { .. })) {
            self.grab = None;
        }
        self.keys.focus_lost();
    }

    /// Applies `change` to the active workspace and resizes as it asks.
    fn change(&mut self, effects: &mut Vec<Effect>, change: fn(&mut Workspace) -> bool) {
        self.resize(effects, |workspaces| {
            workspaces.change(change);
        });
    }

    /// Makes the focused pane `cells` larger with `adjust`, or smaller if
    /// negative.
    fn adjust(
        &mut self,
        effects: &mut Vec<Effect>,
        adjust: fn(&mut Workspace, i16) -> bool,
        cells: i16,
    ) {
        self.resize(effects, |workspaces| {
            workspaces.change(|workspace| adjust(workspace, cells));
        });
    }

    /// Gives the focused pane or the active workspace the name in `text`, or
    /// takes its name away if that is blank.
    fn rename(&mut self, target: Rename, text: &str) {
        let name: String = text.trim().chars().take(TITLE_LIMIT).collect();
        match target {
            Rename::Pane => {
                if let Some(pane) = self.workspaces.active().focused() {
                    set_name(&mut self.pane_names, pane, name);
                }
            }
            Rename::Workspace => {
                let id = self.workspaces.active().id();
                set_name(&mut self.workspace_names, id, name);
            }
        }
    }

    /// Keeps `pane` on screen, though its program has ended.
    fn end(&mut self, pane: PaneId, status: Option<ExitStatus>) {
        // It may have been closed while this was on its way.
        if !self.workspaces.panes().any(|at| at.pane == pane) {
            return;
        }
        let status = described(status);
        // Nothing is left to tell of the mouse.
        self.mouse.remove(&pane);
        if self.workspaces.active().focused() == Some(pane) {
            self.notice = vec![format!("{status}; Enter closes the pane")];
            let again = self.rerun_key.as_ref();
            self.notice
                .extend(again.map(|keys| format!("{keys} runs it again")));
        } else if self.activity {
            self.marks.entry(pane).or_insert(Mark::Activity);
        }
        self.ended.insert(pane, status);
    }

    /// Whether the focused pane was kept after its program ended.
    fn focused_ended(&self) -> bool {
        let focused = self.workspaces.active().focused();
        focused.is_some_and(|pane| self.ended.contains_key(&pane))
    }

    /// Asks for the focused pane's program to be run again, if it has ended.
    fn rerun(&mut self, effects: &mut Vec<Effect>) {
        if !self.focused_ended() {
            return;
        }
        let focused = self.workspaces.active().focused();
        let Some((pane, size)) = sizes(&self.workspaces).find(|&(id, _)| Some(id) == focused)
        else {
            return;
        };
        // Cleared now: the new program may end before anything says it started.
        self.ended.remove(&pane);
        self.titles.remove(&pane);
        self.notice.clear();
        // For the new program to hear that it has the focus.
        self.told_focus = None;
        // The screen a selection was being dragged over is gone, and so is
        // the history that was being read.
        if matches!(self.grab, Some(Grab::Select { .. })) {
            self.grab = None;
        }
        self.keys.focus_lost();
        effects.push(Effect::Rerun { pane, size });
    }

    /// Removes `pane`, resizing those that take its room and ending the session
    /// if it was the last.
    fn close(&mut self, effects: &mut Vec<Effect>, pane: PaneId) {
        self.mouse.remove(&pane);
        self.titles.remove(&pane);
        self.pane_names.remove(&pane);
        self.ended.remove(&pane);
        self.marks.remove(&pane);
        self.hidden.remove(&pane);
        let mut closed = false;
        self.resize(effects, |workspaces| closed = workspaces.close(pane));
        if closed && self.workspaces.is_empty() {
            effects.push(Effect::Exit);
        }
    }

    /// Fits the session to a client of this size.
    fn set_view(&mut self, effects: &mut Vec<Effect>, size: Size) {
        self.size = size;
        self.barred = barred(self.status_bar, size);
        let area = pane_area(size, self.barred);
        self.resize(effects, |workspaces| {
            workspaces.set_view(area.cols, area.rows);
        });
    }

    /// Takes up everything in `settings` but the session's name, which stays
    /// that of the server.
    fn apply(&mut self, effects: &mut Vec<Effect>, settings: Settings) {
        self.help = settings.bindings.help();
        self.help_key = settings.bindings.help_key();
        self.rerun_key = settings.bindings.rerun_key();
        self.hints = settings.bindings.hints();
        self.empty_hint = settings.bindings.empty_hint();
        self.keys.rebind(settings.bindings);
        self.resize_step = settings.resize_step;
        self.bell = settings.bell;
        // A button held as the mouse is turned off reports no release.
        if !settings.mouse {
            self.grab = None;
        }
        if !settings.activity {
            self.marks.retain(|_, mark| *mark != Mark::Activity);
        } else if !self.activity {
            // For `settle` to watch what is already out of sight.
            self.hidden.clear();
        }
        self.activity = settings.activity;
        self.status_bar = settings.status_bar;
        self.set_view(effects, self.size);
    }

    /// Applies `change` and resizes the panes it gave another size.
    fn resize(&mut self, effects: &mut Vec<Effect>, change: impl FnOnce(&mut Workspaces)) {
        let before: Vec<_> = sizes(&self.workspaces).collect();
        change(&mut self.workspaces);
        effects.extend(
            sizes(&self.workspaces)
                .filter(|&(pane, size)| before.iter().any(|&(id, old)| id == pane && old != size))
                .map(|(pane, size)| Effect::Resize { pane, size }),
        );
    }

    /// Acts on a mouse event.
    fn mouse(&mut self, effects: &mut Vec<Effect>, mouse: Mouse) {
        match mouse.kind() {
            Kind::Press(button) => self.press(effects, mouse, button),
            Kind::Drag => self.follow(effects, mouse),
            Kind::Release => self.release(effects, mouse),
            Kind::WheelUp => self.wheel(effects, mouse, true),
            Kind::WheelDown => self.wheel(effects, mouse, false),
            Kind::Other => {
                if let Some(at) = self.pane_under(mouse)
                    && let Some(modes) = self.reports(at.pane)
                {
                    tell(effects, modes, at, mouse);
                }
            }
        }
    }

    /// A button went down. The left one focuses the pane under it, or the one
    /// named where it is in the bar.
    fn press(&mut self, effects: &mut Vec<Effect>, mouse: Mouse, button: u8) {
        self.grab = None;
        if button == 0
            && let Some(target) = self.bar_under(mouse)
        {
            self.click_bar(effects, target);
            return;
        }
        let Some(at) = self.pane_under(mouse) else {
            if button == 0 {
                let border = self.workspaces.active().border_at(mouse.col, mouse.row);
                self.grab = border.map(Grab::Border);
            }
            return;
        };
        if button == 0 && self.workspaces.active().focused() != Some(at.pane) {
            self.focus(effects, at.pane);
            // The pane slid from under the pointer: the click only focuses.
            let moved = self
                .placement(at.pane)
                .is_none_or(|now| (now.x, now.y) != (at.x, at.y));
            if moved {
                return;
            }
        }
        if let Some(modes) = self.reports(at.pane) {
            tell(effects, modes, at, mouse);
            self.grab = Some(Grab::Report(at.pane));
        } else if button == 0 {
            self.grab = Some(Grab::Select {
                pane: at.pane,
                from: local(at, mouse),
                live: None,
            });
        }
    }

    /// What the bar last drawn shows where the event was.
    fn bar_under(&self, mouse: Mouse) -> Option<BarTarget> {
        let bar = self.scene.bar.as_ref()?;
        // The search prompt is drawn over the bar.
        if self.scene.prompt.is_some() || mouse.row != self.scene.view.rows {
            return None;
        }
        bar_target(bar, self.scene.view.cols, mouse.col)
    }

    /// Goes to what was clicked in the bar.
    fn click_bar(&mut self, effects: &mut Vec<Effect>, target: BarTarget) {
        match target {
            BarTarget::Workspace(at) => {
                if at != self.workspaces.position().0 {
                    self.leave_history(effects);
                    // Switching changes no pane's size.
                    self.workspaces.switch_to(at);
                    self.tell_focus(effects);
                }
            }
            BarTarget::Pane(pane) => {
                // A zoom hides panes the bar still names.
                let other = self
                    .workspaces
                    .active()
                    .panes()
                    .any(|at| at.pane == pane && !at.focused);
                if other {
                    self.focus(effects, pane);
                }
            }
        }
    }

    /// Focuses `pane`, returning the one left to its live output.
    fn focus(&mut self, effects: &mut Vec<Effect>, pane: PaneId) {
        // A selection being dragged over the pane left behind ends with it: its
        // release must not act on the view of the new one.
        if matches!(self.grab, Some(Grab::Select { .. })) {
            self.grab = None;
        }
        self.leave_history(effects);
        // Ends a zoom, which gives the pane that had it its size back.
        self.resize(effects, |workspaces| {
            workspaces.change(|workspace| workspace.focus(pane));
        });
        // Before anything the program is told of the click or the wheel.
        self.tell_focus(effects);
    }

    /// Returns the focused pane to its live output, if its history is being
    /// read, as it is about to lose the focus.
    fn leave_history(&mut self, effects: &mut Vec<Effect>) {
        if self.keys.scrolling()
            && let Some(pane) = self.workspaces.active().focused()
        {
            let scroll = Scroll::Stop;
            effects.push(Effect::Scroll { pane, scroll });
            self.keys.focus_lost();
        }
    }

    /// Tells the pane that lost the focus, then the one that gained it.
    fn tell_focus(&mut self, effects: &mut Vec<Effect>) {
        let focused = self.workspaces.active().focused();
        let focused = focused.filter(|_| self.host_focused);
        if focused == self.told_focus {
            return;
        }
        if let Some(pane) = self.told_focus
            && self.workspaces.panes().any(|at| at.pane == pane)
        {
            let focused = false;
            effects.push(Effect::Focus { pane, focused });
        }
        if let Some(pane) = focused {
            let focused = true;
            effects.push(Effect::Focus { pane, focused });
        }
        self.told_focus = focused;
    }

    /// The wheel turned one step over a pane.
    fn wheel(&mut self, effects: &mut Vec<Effect>, mouse: Mouse, up: bool) {
        let Some(at) = self.pane_under(mouse) else {
            return;
        };
        let pane = at.pane;
        let focused = self.workspaces.active().focused() == Some(pane);
        let lines = i32::from(WHEEL_LINES);
        let scroll = Scroll::Lines(if up { lines } else { -lines });
        if focused && self.keys.scrolling() {
            effects.push(Effect::Scroll { pane, scroll });
            return;
        }
        if let Some(modes) = self.reports(pane) {
            tell(effects, modes, at, mouse);
            return;
        }
        if let Some(modes) = self.mouse.get(&pane).filter(|modes| modes.wheel_keys) {
            let arrow: &[u8] = match (modes.app_cursor, up) {
                (false, true) => b"\x1b[A",
                (false, false) => b"\x1b[B",
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1bOB",
            };
            let bytes = arrow.repeat(usize::from(WHEEL_LINES));
            effects.push(Effect::Write { pane, bytes });
            return;
        }
        // Below live output there is nothing to scroll to.
        if !up {
            return;
        }
        if !focused {
            self.focus(effects, pane);
        }
        self.keys.browse();
        effects.push(Effect::Scroll { pane, scroll });
    }

    /// The pointer moved with a button held, which belongs to the pane or the
    /// line that was pressed.
    fn follow(&mut self, effects: &mut Vec<Effect>, mouse: Mouse) {
        match self.grab {
            Some(Grab::Report(pane)) => {
                if let Some(at) = self.placement(pane)
                    && let Some(modes) = self.reports(pane)
                {
                    tell(effects, modes, at, mouse);
                }
            }
            Some(Grab::Select { pane, from, live }) => {
                // A key may have moved the focus since the press.
                let Some(at) = self.placement(pane).filter(|at| at.focused) else {
                    self.grab = None;
                    return;
                };
                let live = live.unwrap_or_else(|| {
                    let (col, row) = from;
                    let scroll = Scroll::SelectFrom { col, row };
                    effects.push(Effect::Scroll { pane, scroll });
                    self.keys.browse()
                });
                let scroll = Scroll::SelectTo {
                    col: i32::from(mouse.col) - at.x,
                    row: i32::from(mouse.row) - at.y,
                };
                effects.push(Effect::Scroll { pane, scroll });
                self.grab = Some(Grab::Select {
                    pane,
                    from,
                    live: Some(live),
                });
            }
            Some(Grab::Border(border)) => self.resize(effects, |workspaces| {
                workspaces.change(|workspace| workspace.drag(border, mouse.col, mouse.row));
            }),
            None => {}
        }
    }

    /// The button went up.
    fn release(&mut self, effects: &mut Vec<Effect>, mouse: Mouse) {
        match self.grab {
            Some(Grab::Report(_)) => self.follow(effects, mouse),
            Some(Grab::Select {
                pane,
                live: Some(live),
                ..
            }) => {
                // Back to live output only if the drag started there.
                let scroll = if live {
                    self.keys.stop_scrolling();
                    Scroll::Copy
                } else {
                    Scroll::Yank
                };
                effects.push(Effect::Scroll { pane, scroll });
            }
            Some(Grab::Select { live: None, .. } | Grab::Border(_)) | None => {}
        }
        self.grab = None;
    }

    fn pane_under(&self, mouse: Mouse) -> Option<Placement> {
        self.workspaces.active().pane_at(mouse.col, mouse.row)
    }

    /// Where `pane` is, if it is on screen.
    fn placement(&self, pane: PaneId) -> Option<Placement> {
        self.workspaces
            .active()
            .visible()
            .find(|placement| placement.pane == pane)
    }

    /// The modes of `pane`, if its program is to be told of the mouse: it asked,
    /// and the user is not reading the pane's history.
    fn reports(&self, pane: PaneId) -> Option<MouseModes> {
        if self.keys.scrolling() && self.workspaces.active().focused() == Some(pane) {
            return None;
        }
        let modes = self.mouse.get(&pane).copied()?;
        (modes.reports != Reports::Off).then_some(modes)
    }

    /// Lets go of a pane, or the line between two, once it is off screen: closed,
    /// zoomed over, or in another workspace.
    fn drop_lost_grab(&mut self) {
        let lost = |pane| self.placement(pane).is_none();
        if let Some(grab) = self.grab
            && match grab {
                Grab::Report(pane) | Grab::Select { pane, .. } => lost(pane),
                Grab::Border(border) => lost(border.first) || lost(border.second),
            }
        {
            self.grab = None;
        }
    }

    /// Forgets the marks of what is now seen, and watches the panes that just
    /// went out of sight.
    fn settle(&mut self, effects: &mut Vec<Effect>) {
        let active = self.workspaces.active();
        if let Some(pane) = active.focused() {
            self.marks.remove(&pane);
        }
        let visible: HashSet<_> = active.visible().map(|at| at.pane).collect();
        // A bell stays until its pane is focused.
        self.marks
            .retain(|pane, mark| *mark == Mark::Bell || !visible.contains(pane));
        let mut hidden = HashSet::new();
        for at in self.workspaces.panes() {
            if visible.contains(&at.pane) {
                continue;
            }
            hidden.insert(at.pane);
            if self.activity && !self.hidden.contains(&at.pane) {
                effects.push(Effect::Watch(at.pane));
            }
        }
        self.hidden = hidden;
        // A name goes with its workspace.
        let workspaces = &self.workspaces;
        self.workspace_names
            .retain(|&id, _| workspaces.iter().any(|workspace| workspace.id() == id));
    }

    /// Ends `effects` with the new scene, if there is one to show.
    fn draw(&mut self, effects: &mut Vec<Effect>) {
        if self.workspaces.is_empty() {
            return;
        }
        let scene = self.scene();
        if scene != self.scene {
            self.scene = scene.clone();
            effects.push(Effect::Draw(scene));
        }
    }

    /// The active workspace, with the bar, the help, the hint and the open
    /// prompt if they are shown.
    fn scene(&self) -> Scene {
        let mut scene = Scene::from(self.workspaces.active());
        scene.bar = self.barred.then(|| {
            let (active, workspaces) = self.workspaces.position();
            let panes = self.workspaces.active().panes();
            let panes = panes.map(|placed| {
                let name =
                    (self.pane_names.get(&placed.pane)).or_else(|| self.titles.get(&placed.pane));
                // The status goes first, so a long name is what gets cut.
                let name = match (self.ended.get(&placed.pane), name) {
                    (Some(status), Some(name)) => format!("{status}: {name}"),
                    (Some(status), None) => status.clone(),
                    (None, Some(name)) => name.clone(),
                    (None, None) => "shell".into(),
                };
                BarPane {
                    pane: placed.pane,
                    name,
                    focused: placed.focused,
                    mark: self.marks.get(&placed.pane).copied(),
                }
            });
            let mode = self.keys.bar_mode();
            Bar {
                session: self.session.clone(),
                workspaces: (self.workspaces.iter().take(workspaces).enumerate())
                    .map(|(at, workspace)| {
                        // The active one's panes are listed with their own.
                        let panes = workspace.panes().filter(|_| at != active);
                        BarWorkspace {
                            name: self.workspace_names.get(&workspace.id()).cloned(),
                            mark: panes
                                .filter_map(|at| self.marks.get(&at.pane).copied())
                                .max(),
                        }
                    })
                    .collect(),
                active,
                panes: panes.collect(),
                hints: match mode {
                    BarMode::Prefix => self.hints.clone(),
                    _ => Vec::new(),
                },
                mode,
                help_key: self.help_key.clone(),
                zoomed: self.workspaces.active().is_zoomed(),
            }
        });
        // Or Enter may arrive encoded, if the program left it asked for.
        scene.legacy_keys = self.keys.reads_keys() || self.focused_ended();
        scene.prompt = self.keys.prompt().map(|query| Prompt {
            label: match self.keys.renaming() {
                None => "/",
                Some(Rename::Pane) => "Rename pane: ",
                Some(Rename::Workspace) => "Rename workspace: ",
            },
            text: query.to_string(),
        });
        scene.help = self.keys.helping().then(|| self.help.clone());
        scene.notice = self.notice.clone();
        if scene.panes.is_empty() {
            scene.hint = self.empty_hint.clone();
        }
        scene
    }
}

/// Whether a view of `size` has a row for the status bar: it never takes the
/// only one.
fn barred(status_bar: bool, size: Size) -> bool {
    status_bar && size.rows >= 2
}

/// What a view of `size` leaves for the panes.
fn pane_area(size: Size, barred: bool) -> Size {
    Size {
        rows: size.rows - u16::from(barred),
        ..size
    }
}

/// The cell of the pane at `at` nearest to where the event was.
fn local(at: Placement, mouse: Mouse) -> (u16, u16) {
    let within = |cell: u16, start: i32, len: u16| {
        let last = i32::from(len.saturating_sub(1));
        // Within `0..len`, so it fits in `u16`.
        (i32::from(cell) - start).clamp(0, last) as u16
    };
    (
        within(mouse.col, at.x, at.cols),
        within(mouse.row, at.y, at.rows),
    )
}

/// Writes the event to the program of the pane at `at`, in the form it asked for.
fn tell(effects: &mut Vec<Effect>, modes: MouseModes, at: Placement, mouse: Mouse) {
    let (col, row) = local(at, mouse);
    if let Some(bytes) = mouse.report(modes, col, row) {
        let pane = at.pane;
        effects.push(Effect::Write { pane, bytes });
    }
}

/// The size of every pane, in view or not, in every workspace.
fn sizes(workspaces: &Workspaces) -> impl Iterator<Item = (PaneId, Size)> {
    workspaces.panes().map(|placement| {
        let size = Size {
            cols: placement.cols,
            rows: placement.rows,
        };
        (placement.pane, size)
    })
}

/// How a program ended, as said of its pane.
fn described(status: Option<ExitStatus>) -> String {
    let code = status.and_then(|status| status.code());
    let signal = status.and_then(|status| status.signal());
    match (code, signal) {
        (Some(code), _) => format!("exited {code}"),
        (None, Some(signal)) => format!("killed by signal {signal}"),
        (None, None) => "ended".into(),
    }
}

/// Sets the name under `key`, or removes it if `name` is empty.
fn set_name<K: std::hash::Hash + Eq>(names: &mut HashMap<K, String>, key: K, name: String) {
    if name.is_empty() {
        names.remove(&key);
    } else {
        names.insert(key, name);
    }
}

/// The lines of `text`, for a notice, which is drawn as it is.
fn printable(text: &str) -> Vec<String> {
    let printable = |c: char| if c.is_control() { ' ' } else { c };
    let lines = text.lines();
    lines
        .map(|line| line.chars().map(printable).collect())
        .collect()
}

/// Advances the session by one event. Nothing happens after [`Effect::Exit`].
pub fn update(state: &mut State, event: Event) -> Vec<Effect> {
    let mut effects = Vec::new();
    // The session has ended.
    if state.workspaces.is_empty() {
        return effects;
    }
    match event {
        Event::Input(bytes) => {
            let actions = state.keys.feed(&bytes);
            // The pointer only passing over is not an answer to a notice.
            let motion = |action: &Action| matches!(action, Action::Mouse(mouse) if mouse.kind() == Kind::Other);
            if actions.is_empty() || !actions.iter().all(motion) {
                state.notice.clear();
            }
            for action in actions {
                match action {
                    // A finished program reads nothing: Enter alone closes its
                    // pane, and the rest is dropped.
                    Action::Send(bytes) if state.focused_ended() => {
                        if bytes == b"\r" {
                            state.run(&mut effects, Command::Close);
                        }
                    }
                    Action::Paste(_) if state.focused_ended() => {}
                    Action::Send(bytes) => {
                        if let Some(pane) = state.workspaces.active().focused() {
                            effects.push(Effect::Write { pane, bytes });
                        }
                    }
                    Action::Run(command) => state.run(&mut effects, command),
                    Action::Launch(program) => state.launch(&mut effects, program),
                    Action::Mouse(mouse) => state.mouse(&mut effects, mouse),
                    Action::Search(text) => {
                        if let Some(pane) = state.workspaces.active().focused() {
                            effects.push(Effect::Search { pane, text });
                        }
                    }
                    Action::Rename(target, name) => state.rename(target, &name),
                    Action::Paste(part) => {
                        if let Some(pane) = state.workspaces.active().focused() {
                            effects.push(Effect::Paste { pane, part });
                        }
                    }
                }
                state.drop_lost_grab();
                // Before what a later action writes to the pane.
                state.tell_focus(&mut effects);
                // Nothing is left to act on after `Exit`.
                if state.workspaces.is_empty() {
                    break;
                }
            }
        }
        Event::Attach(size) => {
            state.grab = None;
            // The client before may have left in the middle of a paste.
            if state.keys.end_paste()
                && let Some(pane) = state.workspaces.active().focused()
            {
                let part = Paste::End;
                effects.push(Effect::Paste { pane, part });
            }
            state.set_view(&mut effects, size);
        }
        Event::Resize(size) => state.set_view(&mut effects, size),
        Event::PaneExited(pane) => {
            let focused = state.workspaces.active().focused();
            state.close(&mut effects, pane);
            // Or the pane focused next would ignore typing.
            if state.workspaces.active().focused() != focused {
                state.keys.focus_lost();
            }
        }
        Event::PaneEnded(pane, status) => state.end(pane, status),
        Event::PaneMouse(pane, modes) => {
            // The pane may have been closed, or its program ended, while this
            // was on its way.
            let open = state.workspaces.panes().any(|at| at.pane == pane);
            if open && !state.ended.contains_key(&pane) {
                state.mouse.insert(pane, modes);
            }
        }
        Event::PaneTitle(pane, title) => {
            // A title is drawn as it is, so a control character in it would
            // reach the client's terminal.
            let title: String = title
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(TITLE_LIMIT)
                .collect();
            if title.is_empty() {
                state.titles.remove(&pane);
            } else if state.workspaces.panes().any(|at| at.pane == pane) {
                state.titles.insert(pane, title);
            }
        }
        Event::PaneBell(pane) => {
            if state.workspaces.panes().any(|at| at.pane == pane) {
                if state.bell {
                    effects.push(Effect::Bell);
                }
                // `settle` takes it off again if the pane is the focused one.
                state.marks.insert(pane, Mark::Bell);
            }
        }
        Event::PaneActivity(pane) => {
            // One may still be watched from before activity was turned off.
            if state.activity && state.workspaces.panes().any(|at| at.pane == pane) {
                state.marks.entry(pane).or_insert(Mark::Activity);
            }
        }
        Event::HostFocus(focused) => state.host_focused = focused,
        Event::Reloaded(Ok(settings)) => {
            state.apply(&mut effects, *settings);
            state.notice = vec!["Settings reloaded".into()];
        }
        // It quotes the file, or the program's name.
        Event::Reloaded(Err(error)) | Event::SpawnFailed(error) => {
            state.notice = printable(&error);
        }
        Event::RerunFailed(pane, error) => {
            // The pane may have been closed while this was on its way.
            if state.workspaces.panes().any(|at| at.pane == pane) {
                state.ended.insert(pane, "not started".into());
                state.notice = printable(&error);
            }
        }
        Event::Run(command) => state.run_unasked(&mut effects, command),
    }
    state.drop_lost_grab();
    state.tell_focus(&mut effects);
    state.settle(&mut effects);
    state.draw(&mut effects);
    effects
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const VIEW: Size = Size { cols: 80, rows: 24 };
    /// A pane opened right of the only one, and what that one keeps.
    const HALF: Size = Size { cols: 39, rows: 24 };
    const LEFT: Size = Size { cols: 40, rows: 24 };

    /// The defaults without the status bar, so panes are as tall as the view.
    fn settings() -> Settings {
        Settings {
            status_bar: false,
            // Its `Watch` effects would show in every list asserted.
            activity: false,
            ..Settings::default()
        }
    }

    /// The scene of a session without the status bar.
    fn scene_of(state: &State) -> Scene {
        let mut scene = Scene::from(state.workspaces.active());
        scene.legacy_keys = state.keys.reads_keys();
        if scene.panes.is_empty() {
            scene.hint = Settings::default().bindings.empty_hint();
        }
        scene
    }

    mod lifecycle {
        use super::*;

        fn drawn(state: &State) -> Effect {
            Effect::Draw(scene_of(state))
        }

        #[test]
        fn starts_with_one_pane() {
            let (state, effects) = State::new(VIEW, settings());
            let spawn = Effect::Spawn {
                pane: PaneId(0),
                size: VIEW,
                from: None,
                program: None,
                keep: false,
            };
            assert_eq!(effects, [spawn, drawn(&state)]);
        }

        #[test]
        fn input_goes_to_the_focused_pane() {
            let (mut state, _) = State::new(VIEW, settings());
            let effects = update(&mut state, Event::Input(b"ls\r".to_vec()));
            let write = Effect::Write {
                pane: PaneId(0),
                bytes: b"ls\r".to_vec(),
            };
            assert_eq!(effects, [write]);
        }

        #[test]
        fn a_paste_goes_to_the_focused_pane() {
            let (mut state, _) = State::new(VIEW, settings());
            let effects = update(&mut state, Event::Input(b"\x1b[200~a\x1b[201~".to_vec()));
            let parts = [Paste::Start, Paste::Text(b"a".to_vec()), Paste::End];
            let wanted = parts.map(|part| Effect::Paste {
                pane: PaneId(0),
                part,
            });
            assert_eq!(effects, wanted);
        }

        #[test]
        fn attaching_ends_a_paste_before_resizing() {
            let (mut state, _) = State::new(VIEW, settings());
            update(&mut state, Event::Input(b"\x1b[200~a".to_vec()));
            let size = Size {
                cols: 100,
                rows: 24,
            };
            let effects = update(&mut state, Event::Attach(size));
            let end = Effect::Paste {
                pane: PaneId(0),
                part: Paste::End,
            };
            assert_eq!(effects[0], end);
            assert!(matches!(effects[1], Effect::Resize { .. }));
            // Only once.
            assert_eq!(update(&mut state, Event::Attach(size)), []);
        }

        #[test]
        fn input_is_incomplete_until_a_paste_or_a_report_ends() {
            let (mut state, _) = State::new(VIEW, settings());
            assert!(!state.mid_input());
            for (start, end) in [
                (&b"\x1b[200~a"[..], &b"\x1b[201~"[..]),
                (b"\x1b[<0;1", b";1M"),
            ] {
                update(&mut state, Event::Input(start.to_vec()));
                assert!(state.mid_input(), "{start:?}");
                update(&mut state, Event::Input(end.to_vec()));
                assert!(!state.mid_input(), "{end:?}");
            }
        }

        #[test]
        fn a_paste_is_not_carried_to_the_next_pane() {
            let (mut state, _) = State::new(VIEW, settings());
            update(&mut state, Event::Input(b"\x02c\x1b[200~a".to_vec()));
            update(&mut state, Event::PaneExited(PaneId(1)));
            let effects = update(&mut state, Event::Input(b"b\x1b[201~".to_vec()));
            assert_eq!(effects, []);
        }

        #[test]
        fn resizing_the_view_resizes_every_pane() {
            let (mut state, _) = State::new(VIEW, settings());
            for _ in 0..2 {
                state.open(&mut Vec::new(), Workspace::open);
            }
            let size = Size {
                cols: 100,
                rows: 30,
            };
            let effects = update(&mut state, Event::Resize(size));
            let resized = [(0, 50, 30), (1, 49, 15), (2, 49, 14)];
            let resized = resized.map(|(pane, cols, rows)| Effect::Resize {
                pane: PaneId(pane),
                size: Size { cols, rows },
            });
            assert_eq!(effects[..3], resized);
            assert_eq!(effects[3..], [drawn(&state)]);
            assert_eq!(update(&mut state, Event::Resize(size)), []);
        }

        #[test]
        fn an_exited_pane_gives_its_room_to_its_sibling() {
            let (mut state, _) = State::new(VIEW, settings());
            state.open(&mut Vec::new(), Workspace::open);
            state.draw(&mut Vec::new());
            let effects = update(&mut state, Event::PaneExited(PaneId(0)));
            let resize = Effect::Resize {
                pane: PaneId(1),
                size: VIEW,
            };
            assert_eq!(effects, [resize, drawn(&state)]);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(1)));
        }

        #[test]
        fn the_last_exit_ends_the_session() {
            let (mut state, _) = State::new(VIEW, settings());
            let exited = Event::PaneExited(PaneId(0));
            assert_eq!(update(&mut state, exited.clone()), [Effect::Exit]);
            assert_eq!(update(&mut state, exited), []);
            assert_eq!(update(&mut state, Event::Input(b"a".to_vec())), []);
        }

        #[test]
        fn an_empty_workspace_draws_no_panes() {
            let (mut state, _) = State::new(VIEW, settings());
            assert!(state.workspaces.switch_down());
            let mut effects = Vec::new();
            state.draw(&mut effects);
            let scene = Scene {
                view: VIEW,
                workspace: 1,
                hint: Settings::default().bindings.empty_hint(),
                ..Scene::default()
            };
            assert_eq!(effects, [Effect::Draw(scene)]);
        }

        #[test]
        fn an_unknown_pane_is_ignored() {
            let (mut state, _) = State::new(VIEW, settings());
            assert_eq!(update(&mut state, Event::PaneExited(PaneId(9))), []);
        }

        #[test]
        fn mouse_modes_are_kept_while_the_pane_is_open() {
            let (mut state, _) = State::new(VIEW, settings());
            state.open(&mut Vec::new(), Workspace::open);
            state.draw(&mut Vec::new());
            let modes = MouseModes {
                sgr: true,
                ..MouseModes::default()
            };
            assert_eq!(update(&mut state, Event::PaneMouse(PaneId(0), modes)), []);
            assert_eq!(state.mouse.get(&PaneId(0)), Some(&modes));

            update(&mut state, Event::PaneExited(PaneId(0)));
            update(&mut state, Event::PaneMouse(PaneId(0), modes));
            assert!(state.mouse.is_empty());
        }
    }

    mod commands {
        use super::*;

        /// A session that has read `input`, and the effects of reading it.
        fn after(input: &[u8]) -> (State, Vec<Effect>) {
            let (mut state, _) = State::new(VIEW, settings());
            let effects = update(&mut state, Event::Input(input.to_vec()));
            (state, effects)
        }

        fn write(pane: u64, bytes: &[u8]) -> Effect {
            Effect::Write {
                pane: PaneId(pane),
                bytes: bytes.to_vec(),
            }
        }

        fn drawn(state: &State) -> Effect {
            Effect::Draw(scene_of(state))
        }

        #[test]
        fn open_splits_the_focused_pane() {
            let (state, effects) = after(b"\x02c");
            let resize = Effect::Resize {
                pane: PaneId(0),
                size: LEFT,
            };
            let spawn = Effect::Spawn {
                pane: PaneId(1),
                size: HALF,
                from: Some(PaneId(0)),
                program: None,
                keep: false,
            };
            assert_eq!(effects, [resize, spawn, drawn(&state)]);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(1)));
        }

        #[test]
        fn a_new_pane_comes_from_the_focused_one_if_any() {
            let (mut state, _) = after(b"\x02c\x02h");
            let effects = update(&mut state, Event::Input(b"\x02c".to_vec()));
            let from = Some(PaneId(0));
            assert!(matches!(effects[1], Effect::Spawn { from: f, .. } if f == from));

            // Opening below does nothing there.
            let (_, effects) = after(b"\x02J\x02c");
            let spawned = effects
                .iter()
                .any(|effect| matches!(effect, Effect::Spawn { from: None, .. }));
            assert!(spawned, "{effects:?}");
        }

        #[test]
        fn legacy_keys_are_asked_for_while_emaki_reads_them() {
            let (mut state, _) = State::new(VIEW, settings());
            // The bar is off, so nothing else changes on the prefix.
            let mut drawn = |input: &[u8]| {
                let effects = update(&mut state, Event::Input(input.to_vec()));
                effects.iter().rev().find_map(|effect| match effect {
                    Effect::Draw(scene) => Some(scene.legacy_keys),
                    _ => None,
                })
            };
            assert_eq!(drawn(b"\x02"), Some(true));
            // A repeat: the next key may be the pane's.
            drawn(b"c");
            assert_eq!(drawn(b"\x02"), Some(true));
            assert_eq!(drawn(b"h"), Some(false));
            assert_eq!(drawn(b"x\x02["), Some(true));
            assert_eq!(drawn(b"q"), Some(false));
            assert_eq!(drawn(b"\x02?"), Some(true));
            assert_eq!(drawn(b"z"), Some(false));
        }

        #[test]
        fn close_gives_the_room_back() {
            let (mut state, _) = after(b"\x02c");
            let effects = update(&mut state, Event::Input(b"\x02x".to_vec()));
            let close = Effect::Close(PaneId(1));
            let resize = Effect::Resize {
                pane: PaneId(0),
                size: VIEW,
            };
            assert_eq!(effects, [close, resize, drawn(&state)]);
            assert_eq!(update(&mut state, Event::PaneExited(PaneId(1))), []);
        }

        /// The effect that gives `pane` a height, right of the other.
        fn resized(pane: u64, rows: u16) -> Effect {
            Effect::Resize {
                pane: PaneId(pane),
                size: Size { rows, ..HALF },
            }
        }

        #[test]
        fn open_below_resizes_only_the_split_pane() {
            let (mut state, _) = after(b"\x02c");
            let effects = update(&mut state, Event::Input(b"\x02v".to_vec()));
            let spawn = Effect::Spawn {
                pane: PaneId(2),
                size: Size { rows: 11, ..HALF },
                from: Some(PaneId(1)),
                program: None,
                keep: false,
            };
            assert_eq!(effects, [resized(1, 12), spawn, drawn(&state)]);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(2)));
        }

        #[test]
        fn a_program_key_opens_a_pane_for_its_program() {
            let (mut state, _) = after(b"\x02c");
            let argv = vec!["lazygit".to_string()];
            let program = Program {
                open: Command::OpenBelow,
                argv: argv.clone(),
                keep: false,
            };
            let bindings = Bindings::default()
                .with_programs([(Key::Char('g'), program)])
                .unwrap();
            state.keys.rebind(bindings);
            let effects = update(&mut state, Event::Input(b"\x02g".to_vec()));
            let spawn = Effect::Spawn {
                pane: PaneId(2),
                size: Size { rows: 11, ..HALF },
                from: Some(PaneId(1)),
                program: Some(argv),
                keep: false,
            };
            assert_eq!(effects, [resized(1, 12), spawn, drawn(&state)]);
        }

        #[test]
        fn a_program_key_that_keeps_says_so() {
            let (mut state, _) = State::new(VIEW, settings());
            let program = Program {
                open: Command::Open,
                argv: vec!["make".into()],
                keep: true,
            };
            let bindings = Bindings::default()
                .with_programs([(Key::Char('g'), program)])
                .unwrap();
            state.keys.rebind(bindings);
            let effects = update(&mut state, Event::Input(b"\x02g".to_vec()));
            let kept = |effect: &Effect| matches!(effect, Effect::Spawn { keep: true, .. });
            assert!(effects.iter().any(kept), "{effects:?}");
        }

        #[test]
        fn a_command_from_outside_does_what_its_key_does() {
            for (keys, command) in [
                (&b"\x02c"[..], Command::Open),
                (b"\x02h", Command::FocusLeft),
                (b"\x02x", Command::Close),
            ] {
                let (mut typed, _) = after(b"\x02c");
                let mut run = typed.clone();
                let by_key = update(&mut typed, Event::Input(keys.to_vec()));
                let by_run = update(&mut run, Event::Run(command));
                assert_eq!(by_run, by_key, "{command:?}");
            }
        }

        #[test]
        fn a_command_from_outside_ends_scroll_mode_if_the_focus_moves() {
            let (mut state, _) = after(b"\x02c\x02[");
            update(&mut state, Event::Run(Command::Equalize));
            assert!(state.keys.scrolling());

            let effects = update(&mut state, Event::Run(Command::FocusLeft));
            assert!(!state.keys.scrolling());
            assert!(effects.contains(&scrolled(1, Scroll::Stop)), "{effects:?}");
            let typed = update(&mut state, Event::Input(b"a".to_vec()));
            assert_eq!(typed[0], write(0, b"a"));

            // A pane that is closed has no history to leave.
            update(&mut state, Event::Input(b"\x02[".to_vec()));
            let effects = update(&mut state, Event::Run(Command::Close));
            assert!(!state.keys.scrolling());
            let scrolls = |effect: &Effect| matches!(effect, Effect::Scroll { .. });
            assert!(!effects.iter().any(scrolls), "{effects:?}");
        }

        #[test]
        fn open_below_without_room_does_nothing() {
            let (mut state, _) = State::new(Size { cols: 80, rows: 2 }, settings());
            let effects = update(&mut state, Event::Input(b"\x02v".to_vec()));
            assert_eq!(effects, []);
            assert_eq!(state.next, 1);
        }

        #[test]
        fn closing_or_exiting_in_a_stack_resizes_the_survivor() {
            let (mut state, _) = after(b"\x02v");
            let effects = update(&mut state, Event::Input(b"\x02x".to_vec()));
            let close = Effect::Close(PaneId(1));
            let resize = Effect::Resize {
                pane: PaneId(0),
                size: VIEW,
            };
            assert_eq!(effects, [close, resize, drawn(&state)]);

            let (mut state, _) = after(b"\x02v");
            let effects = update(&mut state, Event::PaneExited(PaneId(0)));
            let resize = Effect::Resize {
                pane: PaneId(1),
                size: VIEW,
            };
            assert_eq!(effects, [resize, drawn(&state)]);
        }

        #[test]
        fn open_right_and_height_commands_resize_the_split() {
            let (mut state, _) = State::new(VIEW, settings());
            let effects = update(&mut state, Event::Input(b"\x02s".to_vec()));
            let resize = Effect::Resize {
                pane: PaneId(0),
                size: LEFT,
            };
            assert_eq!(effects[0], resize);

            update(&mut state, Event::Input(b"\x02v".to_vec()));
            let effects = update(&mut state, Event::Input(b"\x02+".to_vec()));
            let resize = [(1, 7), (2, 16)].map(|(pane, rows)| Effect::Resize {
                pane: PaneId(pane),
                size: Size { rows, ..HALF },
            });
            assert_eq!(effects[..2], resize);
        }

        #[test]
        fn input_follows_the_focus_within_a_stack() {
            let (mut state, _) = after(b"\x02v");
            let input = b"a\x02k b\x02j c".to_vec();
            let effects = update(&mut state, Event::Input(input));
            let expected = [write(1, b"a"), write(0, b" b"), write(1, b" c")];
            assert_eq!(effects, expected);
        }

        #[test]
        fn closing_the_last_pane_exits_and_ignores_the_rest() {
            let (_, effects) = after(b"\x02x\x02cls");
            assert_eq!(effects, [Effect::Close(PaneId(0)), Effect::Exit]);
        }

        #[test]
        fn input_after_a_focus_change_goes_to_the_new_pane() {
            let (mut state, _) = after(b"\x02c\x02h");
            let input = b"a\x02l foo".to_vec();
            let effects = update(&mut state, Event::Input(input));
            let expected = [write(0, b"a"), write(1, b" foo"), drawn(&state)];
            assert_eq!(effects, expected);
        }

        #[test]
        fn focusing_past_the_end_does_nothing() {
            assert_eq!(after(b"\x02lh").1, []);
        }

        #[test]
        fn width_commands_move_the_line_beside_the_focused_pane() {
            let (mut state, _) = after(b"\x02c");
            let cases: [(&[u8], u16, u16); 2] = [(b"\x02=", 35, 44), (b"\x02-", 40, 39)];
            for (input, left, right) in cases {
                let effects = update(&mut state, Event::Input(input.to_vec()));
                let resize = [(0, left), (1, right)].map(|(pane, cols)| Effect::Resize {
                    pane: PaneId(pane),
                    size: Size { cols, rows: 24 },
                });
                assert_eq!(effects[..2], resize, "{input:?}");
                assert_eq!(effects[2..], [drawn(&state)], "{input:?}");
            }
        }

        fn scrolled(pane: u64, scroll: Scroll) -> Effect {
            Effect::Scroll {
                pane: PaneId(pane),
                scroll,
            }
        }

        #[test]
        fn a_query_goes_to_the_focused_pane() {
            let (mut state, _) = after(b"\x02c\x02[");
            let effects = update(&mut state, Event::Input(b"/ab".to_vec()));
            assert!(
                matches!(&effects[..], [Effect::Draw(scene)] if scene.prompt.as_ref().is_some_and(|prompt| prompt.text == "ab"))
            );
            let effects = update(&mut state, Event::Input(b"\r".to_vec()));
            let search = Effect::Search {
                pane: PaneId(1),
                text: "ab".to_string(),
            };
            assert_eq!(effects, [search, drawn(&state)]);
            assert!(state.keys.scrolling());
        }

        #[test]
        fn scroll_keys_move_the_focused_pane_without_drawing() {
            let (mut state, _) = after(b"\x02[");
            let effects = update(&mut state, Event::Input(b"kx".to_vec()));
            assert_eq!(effects, [scrolled(0, Scroll::LineUp)]);
        }

        #[test]
        fn a_focus_change_stops_the_old_pane_before_drawing() {
            let (mut state, _) = after(b"\x02c\x02[");
            let effects = update(&mut state, Event::Input(b"\x02h".to_vec()));
            assert_eq!(effects, [scrolled(1, Scroll::Stop), drawn(&state)]);
        }

        #[test]
        fn a_scrolled_pane_that_exits_leaves_scroll_mode() {
            let (mut state, _) = after(b"\x02c\x02[");
            update(&mut state, Event::PaneExited(PaneId(1)));
            let effects = update(&mut state, Event::Input(b"k".to_vec()));
            assert_eq!(effects, [write(0, b"k")]);
        }

        #[test]
        fn another_pane_exiting_stays_in_scroll_mode() {
            let (mut state, _) = after(b"\x02c\x02[");
            update(&mut state, Event::PaneExited(PaneId(0)));
            let effects = update(&mut state, Event::Input(b"k".to_vec()));
            assert_eq!(effects, [scrolled(1, Scroll::LineUp)]);
        }

        #[test]
        fn settings_give_the_keys_and_step() {
            let settings = Settings {
                bindings: Bindings::new(Key::Char('\x01'), []).unwrap(),
                resize_step: 10,
                mouse: true,
                ..settings()
            };
            let (mut state, effects) = State::new(VIEW, settings);
            let spawn = Effect::Spawn {
                pane: PaneId(0),
                size: VIEW,
                from: None,
                program: None,
                keep: false,
            };
            assert_eq!(effects[0], spawn);
            update(&mut state, Event::Input(b"\x01c".to_vec()));
            let effects = update(&mut state, Event::Input(b"\x01=".to_vec()));
            let resize = Effect::Resize {
                pane: PaneId(1),
                size: Size { cols: 49, rows: 24 },
            };
            assert_eq!(effects[1], resize);
        }

        #[test]
        fn swap_and_equalize_resize_only_what_changes() {
            // Two panes side by side, the left one narrower by a step.
            let (mut state, _) = after(b"\x02s\x02-");
            let resized = |effects: &[Effect]| -> Vec<PaneId> {
                let pane = |effect: &Effect| match effect {
                    Effect::Resize { pane, .. } => Some(*pane),
                    _ => None,
                };
                let mut panes: Vec<PaneId> = effects.iter().filter_map(pane).collect();
                panes.sort_by_key(|pane| pane.0);
                panes
            };
            let mut read = |input: &[u8]| update(&mut state, Event::Input(input.to_vec()));
            // The right pane is last, so there is nothing to swap it with.
            assert_eq!(read(b"\x02>"), []);
            assert_eq!(resized(&read(b"\x02<")), [PaneId(0), PaneId(1)]);
            assert_eq!(resized(&read(b"\x02>")), [PaneId(0), PaneId(1)]);
            assert_eq!(resized(&read(b"\x02e")), [PaneId(0), PaneId(1)]);
            assert_eq!(read(b"\x02e"), []);
        }

        #[test]
        fn detach_leaves_the_panes_running() {
            let (state, effects) = after(b"\x02d");
            assert_eq!(effects, [Effect::Detach]);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(0)));
        }
    }

    mod zoom {
        use super::*;

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        /// Two panes side by side, the right one focused.
        fn split() -> State {
            let (mut state, _) = State::new(VIEW, settings());
            read(&mut state, b"\x02s");
            state
        }

        fn resize(pane: u64, size: Size) -> Effect {
            Effect::Resize {
                pane: PaneId(pane),
                size,
            }
        }

        fn shown(state: &State) -> Vec<PaneId> {
            state.scene.panes.iter().map(|at| at.pane).collect()
        }

        #[test]
        fn zoom_resizes_only_the_focused_pane_and_back() {
            let mut state = split();
            let effects = read(&mut state, b"\x02z");
            assert_eq!(
                effects,
                [resize(1, VIEW), Effect::Draw(state.scene.clone())]
            );
            assert_eq!(shown(&state), [PaneId(1)]);
            let effects = read(&mut state, b"\x02z");
            assert_eq!(
                effects,
                [resize(1, HALF), Effect::Draw(state.scene.clone())]
            );
            assert_eq!(shown(&state), [PaneId(0), PaneId(1)]);
        }

        #[test]
        fn moving_the_focus_ends_the_zoom() {
            let mut state = split();
            read(&mut state, b"\x02z");
            let effects = read(&mut state, b"\x02h");
            assert_eq!(
                effects,
                [resize(1, HALF), Effect::Draw(state.scene.clone())]
            );
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(0)));
            assert_eq!(shown(&state), [PaneId(0), PaneId(1)]);
        }

        #[test]
        fn the_last_pane_ends_the_zoom() {
            let mut state = split();
            read(&mut state, b"\x02z");
            let effects = read(&mut state, b"\x02;");
            assert_eq!(
                effects,
                [resize(1, HALF), Effect::Draw(state.scene.clone())]
            );
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(0)));
            assert_eq!(shown(&state), [PaneId(0), PaneId(1)]);
        }

        #[test]
        fn one_pane_does_not_zoom() {
            let (mut state, _) = State::new(VIEW, settings());
            assert_eq!(read(&mut state, b"\x02z"), []);
        }

        #[test]
        fn a_click_while_zoomed_keeps_the_focus() {
            let mut state = split();
            read(&mut state, b"\x02z");
            // Where the left pane is when the splits show.
            assert_eq!(read(&mut state, b"\x1b[<0;6;1M\x1b[<0;6;1m"), []);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(1)));
            assert!(state.workspaces.active().is_zoomed());
        }
    }

    mod reload {
        use super::*;

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        fn reload(state: &mut State, settings: Settings) -> Vec<Effect> {
            update(state, Event::Reloaded(Ok(Box::new(settings))))
        }

        fn has_activity(state: &State) -> bool {
            state.marks.values().any(|&mark| mark == Mark::Activity)
        }

        #[test]
        fn the_key_asks_for_the_file_again() {
            let (mut state, _) = State::new(VIEW, settings());
            assert_eq!(read(&mut state, b"\x02r"), [Effect::Reload]);
        }

        #[test]
        fn new_settings_replace_the_old_but_the_session_name() {
            let first = Settings {
                session: Some("work".into()),
                ..settings()
            };
            let (mut state, _) = State::new(VIEW, first);
            let changes = [(Key::Char('n'), Some(Command::Open))];
            let next = Settings {
                bindings: Bindings::new(Key::Char('\x01'), changes).unwrap(),
                status_bar: true,
                ..Settings::default()
            };
            let effects = reload(&mut state, next);
            let size = Size { rows: 23, ..VIEW };
            let pane = PaneId(0);
            assert_eq!(effects[0], Effect::Resize { pane, size });
            assert_eq!(state.scene.notice, ["Settings reloaded"]);
            let bar = state.scene.bar.as_ref().expect("no bar");
            assert_eq!(bar.session.as_deref(), Some("work"));
            assert_eq!(bar.help_key.as_deref(), Some("ctrl-a ?"));
            let effects = read(&mut state, b"\x01n");
            assert!(effects.iter().any(|e| matches!(e, Effect::Spawn { .. })));
        }

        #[test]
        fn the_view_keeps_the_size_of_the_last_client() {
            let (mut state, _) = State::new(VIEW, settings());
            let size = Size {
                cols: 100,
                rows: 30,
            };
            update(&mut state, Event::Resize(size));
            reload(&mut state, Settings::default());
            assert_eq!(state.scene.view, Size { rows: 29, ..size });
        }

        #[test]
        fn a_bad_file_only_shows_its_error() {
            let (mut state, _) = State::new(VIEW, settings());
            let error = "line 2\n\t^\x1b[31m".to_string();
            let effects = update(&mut state, Event::Reloaded(Err(error)));
            assert_eq!(effects, [Effect::Draw(state.scene.clone())]);
            assert_eq!(state.scene.notice, ["line 2", " ^ [31m"]);
            assert!(state.scene.bar.is_none());
        }

        #[test]
        fn a_failed_spawn_is_told_until_the_next_input() {
            let (mut state, _) = State::new(VIEW, settings());
            let error = "could not start `a\x1b[31m`: not found".to_string();
            let effects = update(&mut state, Event::SpawnFailed(error));
            assert_eq!(effects, [Effect::Draw(state.scene.clone())]);
            assert_eq!(state.scene.notice, ["could not start `a [31m`: not found"]);
            update(&mut state, Event::Input(b"a".to_vec()));
            assert!(state.scene.notice.is_empty());
        }

        #[test]
        fn input_clears_the_notice_unless_the_pointer_only_moves() {
            // Bare motion, a key, the prefix alone, and a click.
            let cases: [(&[u8], bool); 4] = [
                (b"\x1b[<35;2;2M", true),
                (b"a", false),
                (b"\x02", false),
                (b"\x1b[<0;2;2M", false),
            ];
            for (input, kept) in cases {
                let (mut state, _) = State::new(VIEW, settings());
                reload(&mut state, settings());
                read(&mut state, input);
                assert_eq!(!state.scene.notice.is_empty(), kept, "{input:?}");
            }
        }

        #[test]
        fn turning_the_mouse_off_drops_what_is_held() {
            let (mut state, _) = State::new(VIEW, settings());
            read(&mut state, b"\x1b[<0;2;2M");
            assert!(state.grab.is_some());
            let next = Settings {
                mouse: false,
                ..settings()
            };
            reload(&mut state, next);
            assert!(state.grab.is_none());
        }

        #[test]
        fn activity_is_forgotten_when_off_and_watched_again_when_on() {
            let on = Settings {
                activity: true,
                ..settings()
            };
            let (mut state, _) = State::new(VIEW, on.clone());
            read(&mut state, b"\x02J");
            read(&mut state, b"\x02c");
            update(&mut state, Event::PaneActivity(PaneId(0)));
            assert!(has_activity(&state));

            reload(&mut state, settings());
            assert!(!has_activity(&state));
            update(&mut state, Event::PaneActivity(PaneId(0)));
            assert!(!has_activity(&state));

            let effects = reload(&mut state, on.clone());
            assert!(effects.contains(&Effect::Watch(PaneId(0))));
            // Already on, so it is still watched.
            let effects = reload(&mut state, on);
            assert!(!effects.contains(&Effect::Watch(PaneId(0))));
        }
    }

    mod marks {
        use super::*;

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        /// The defaults, with the bar and activity on.
        fn start() -> State {
            State::new(VIEW, Settings::default()).0
        }

        fn bar(state: &State) -> &Bar {
            state.scene.bar.as_ref().expect("no bar")
        }

        fn pane_marks(state: &State) -> Vec<Option<Mark>> {
            bar(state).panes.iter().map(|pane| pane.mark).collect()
        }

        fn watched(effects: &[Effect]) -> Vec<PaneId> {
            effects
                .iter()
                .filter_map(|effect| match effect {
                    Effect::Watch(pane) => Some(*pane),
                    _ => None,
                })
                .collect()
        }

        fn workspace_marks(state: &State) -> Vec<Option<Mark>> {
            let workspaces = bar(state).workspaces.iter();
            workspaces.map(|workspace| workspace.mark).collect()
        }

        /// Pane 0 in the first workspace, pane 1 in the second, which is shown.
        fn two_workspaces() -> State {
            let mut state = start();
            read(&mut state, b"\x02J");
            read(&mut state, b"\x02c");
            state
        }

        #[test]
        fn a_bell_beats_activity_in_another_workspace() {
            let mut state = two_workspaces();
            update(&mut state, Event::PaneActivity(PaneId(0)));
            assert_eq!(workspace_marks(&state), [Some(Mark::Activity), None]);
            let effects = update(&mut state, Event::PaneBell(PaneId(0)));
            assert_eq!(effects, [Effect::Bell, Effect::Draw(state.scene.clone())]);
            update(&mut state, Event::PaneActivity(PaneId(0)));
            assert_eq!(workspace_marks(&state), [Some(Mark::Bell), None]);

            read(&mut state, b"\x02K");
            assert_eq!(workspace_marks(&state), [None, None]);
            assert_eq!(pane_marks(&state), [None]);
        }

        #[test]
        fn a_bell_from_the_focused_pane_only_rings_the_host() {
            let mut state = start();
            let effects = update(&mut state, Event::PaneBell(PaneId(0)));
            assert_eq!(effects, [Effect::Bell]);
            assert_eq!(pane_marks(&state), [None]);
        }

        #[test]
        fn a_bell_in_sight_stays_until_its_pane_is_focused() {
            let mut state = start();
            read(&mut state, b"\x02s");
            update(&mut state, Event::PaneBell(PaneId(0)));
            assert_eq!(pane_marks(&state), [Some(Mark::Bell), None]);
            update(&mut state, Event::PaneActivity(PaneId(1)));
            read(&mut state, b"\x02h");
            assert_eq!(pane_marks(&state), [None, None]);
        }

        #[test]
        fn zoom_hides_the_other_panes() {
            let mut state = start();
            read(&mut state, b"\x02s");
            assert_eq!(watched(&read(&mut state, b"\x02z")), [PaneId(0)]);
            update(&mut state, Event::PaneActivity(PaneId(0)));
            assert_eq!(pane_marks(&state), [Some(Mark::Activity), None]);
            read(&mut state, b"\x02z");
            assert_eq!(pane_marks(&state), [None, None]);
        }

        #[test]
        fn leaving_again_watches_again() {
            let mut state = two_workspaces();
            assert_eq!(watched(&read(&mut state, b"\x02K")), [PaneId(1)]);
            assert_eq!(watched(&read(&mut state, b"\x02J")), [PaneId(0)]);
            // Still out of sight, so not asked twice.
            let effects = update(&mut state, Event::Resize(VIEW));
            assert_eq!(watched(&effects), []);
            assert_eq!(watched(&read(&mut state, b"\x02K")), [PaneId(1)]);
        }

        #[test]
        fn a_moved_pane_keeps_its_mark() {
            let mut state = start();
            read(&mut state, b"\x02s");
            update(&mut state, Event::PaneBell(PaneId(0)));
            // Takes the focused pane 1 down, leaving pane 0 behind.
            read(&mut state, b"\x02}");
            assert_eq!(workspace_marks(&state), [Some(Mark::Bell), None]);
        }

        #[test]
        fn a_closed_pane_is_forgotten() {
            let mut state = two_workspaces();
            update(&mut state, Event::PaneBell(PaneId(0)));
            update(&mut state, Event::PaneExited(PaneId(0)));
            assert!(state.marks.is_empty() && state.hidden.is_empty());
            assert_eq!(update(&mut state, Event::PaneBell(PaneId(0))), []);
            assert_eq!(update(&mut state, Event::PaneActivity(PaneId(0))), []);
        }

        #[test]
        fn the_host_bell_and_activity_can_be_turned_off() {
            let settings = Settings {
                bell: false,
                activity: false,
                ..Settings::default()
            };
            let (mut state, _) = State::new(VIEW, settings);
            read(&mut state, b"\x02s");
            assert_eq!(watched(&read(&mut state, b"\x02z")), []);
            let effects = update(&mut state, Event::PaneBell(PaneId(0)));
            assert_eq!(effects, [Effect::Draw(state.scene.clone())]);
            assert_eq!(pane_marks(&state), [Some(Mark::Bell), None]);
        }
    }

    mod pointer {
        use super::*;

        /// A session with `panes` panes, the last one focused.
        fn with_panes(panes: usize) -> State {
            let (mut state, _) = State::new(VIEW, settings());
            for _ in 1..panes {
                read(&mut state, b"\x02c");
            }
            state
        }

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        /// The host's report of an event at a cell of the view, counted from 0.
        fn at(code: u16, col: u16, row: u16) -> Vec<u8> {
            format!("\x1b[<{code};{};{}M", col + 1, row + 1).into_bytes()
        }

        fn release(col: u16, row: u16) -> Vec<u8> {
            format!("\x1b[<0;{};{}m", col + 1, row + 1).into_bytes()
        }

        fn ask(state: &mut State, pane: u64, reports: Reports) {
            let modes = MouseModes {
                reports,
                sgr: true,
                ..MouseModes::default()
            };
            update(state, Event::PaneMouse(PaneId(pane), modes));
        }

        fn write(pane: u64, bytes: &[u8]) -> Effect {
            Effect::Write {
                pane: PaneId(pane),
                bytes: bytes.to_vec(),
            }
        }

        fn drawn(state: &State) -> Effect {
            Effect::Draw(scene_of(state))
        }

        fn focused(state: &State) -> Option<PaneId> {
            state.workspaces.active().focused()
        }

        #[test]
        fn a_left_click_focuses_the_pane_under_it() {
            let mut state = with_panes(2);
            let effects = read(&mut state, &at(0, 5, 0));
            assert_eq!(effects, [drawn(&state)]);
            assert_eq!(focused(&state), Some(PaneId(0)));
        }

        #[test]
        fn a_separator_or_another_button_focuses_nothing() {
            let mut state = with_panes(2);
            for input in [at(0, 40, 0), at(1, 5, 0), at(2, 5, 0)] {
                assert_eq!(read(&mut state, &input), [], "{input:?}");
            }
            assert_eq!(focused(&state), Some(PaneId(1)));
        }

        #[test]
        fn a_click_is_told_to_a_program_that_asks() {
            let mut state = with_panes(2);
            ask(&mut state, 0, Reports::Clicks);
            let effects = read(&mut state, &at(0, 5, 2));
            assert_eq!(effects, [write(0, b"\x1b[<0;6;3M"), drawn(&state)]);
            let effects = read(&mut state, &release(5, 2));
            assert_eq!(effects, [write(0, b"\x1b[<0;6;3m")]);
            // Nothing is held any more.
            assert_eq!(read(&mut state, &release(5, 2)), []);
        }

        #[test]
        fn the_drag_and_release_stay_with_the_pressed_pane() {
            let mut state = with_panes(2);
            ask(&mut state, 1, Reports::Drags);
            let effects = read(&mut state, &at(0, 45, 1));
            assert_eq!(effects, [write(1, b"\x1b[<0;5;2M")]);
            let effects = read(&mut state, &at(32, 0, 30));
            assert_eq!(effects, [write(1, b"\x1b[<32;1;24M")]);
            let effects = read(&mut state, &release(79, 0));
            assert_eq!(effects, [write(1, b"\x1b[<0;39;1m")]);
        }

        #[test]
        fn another_button_is_told_without_focusing() {
            let mut state = with_panes(2);
            ask(&mut state, 0, Reports::Clicks);
            let effects = read(&mut state, &at(2, 0, 0));
            assert_eq!(effects, [write(0, b"\x1b[<2;1;1M")]);
        }

        #[test]
        fn a_click_elsewhere_leaves_scroll_mode_first() {
            let mut state = with_panes(2);
            read(&mut state, b"\x02[");
            let effects = read(&mut state, &at(0, 0, 0));
            let stop = Effect::Scroll {
                pane: PaneId(1),
                scroll: Scroll::Stop,
            };
            assert_eq!(effects, [stop, drawn(&state)]);
            assert_eq!(read(&mut state, b"k"), [write(0, b"k")]);
        }

        #[test]
        fn a_scrolled_pane_is_not_told() {
            let mut state = with_panes(1);
            ask(&mut state, 0, Reports::Clicks);
            read(&mut state, b"\x02[");
            assert_eq!(read(&mut state, &at(0, 0, 0)), []);
        }

        fn resized(pane: u64, cols: u16) -> Effect {
            Effect::Resize {
                pane: PaneId(pane),
                size: Size { cols, ..VIEW },
            }
        }

        #[test]
        fn dragging_a_line_resizes_the_panes_beside_it() {
            let mut state = with_panes(2);
            assert_eq!(read(&mut state, &at(0, 40, 0)), []);
            let effects = read(&mut state, &at(32, 30, 5));
            assert_eq!(effects, [resized(0, 30), resized(1, 49), drawn(&state)]);
            assert_eq!(focused(&state), Some(PaneId(1)));
            // The line is where the pointer is already.
            assert_eq!(read(&mut state, &at(32, 30, 9)), []);
            assert_eq!(read(&mut state, &release(30, 9)), []);
            assert_eq!(read(&mut state, &at(32, 50, 9)), []);
        }

        #[test]
        fn a_press_and_release_on_a_line_do_nothing() {
            let mut state = with_panes(2);
            assert_eq!(read(&mut state, &at(0, 40, 0)), []);
            assert_eq!(read(&mut state, &release(40, 0)), []);
            for button in [1, 2] {
                assert_eq!(read(&mut state, &at(button, 40, 0)), []);
                assert!(state.grab.is_none(), "{button}");
            }
        }

        #[test]
        fn dragging_a_line_keeps_scroll_mode() {
            let mut state = with_panes(2);
            read(&mut state, b"\x02[");
            read(&mut state, &at(0, 40, 0));
            read(&mut state, &at(32, 30, 0));
            read(&mut state, &release(30, 0));
            assert!(state.keys.scrolling());
        }

        #[test]
        fn a_grab_ends_with_its_pane_its_workspace_or_its_client() {
            for event in [
                Event::PaneExited(PaneId(1)),
                Event::Input(b"\x02J".to_vec()),
                Event::Attach(VIEW),
            ] {
                let mut state = with_panes(2);
                ask(&mut state, 1, Reports::Drags);
                read(&mut state, &at(0, 45, 0));
                assert!(state.grab.is_some());
                update(&mut state, event.clone());
                assert!(state.grab.is_none(), "{event:?}");
            }
            for event in [
                Event::PaneExited(PaneId(1)),
                Event::Input(b"\x02J".to_vec()),
                Event::Input(b"\x02z".to_vec()),
                Event::Attach(VIEW),
            ] {
                let mut state = with_panes(2);
                read(&mut state, &at(0, 40, 0));
                assert!(state.grab.is_some());
                update(&mut state, event.clone());
                assert!(state.grab.is_none(), "{event:?}");
            }
        }
    }

    mod wheel_and_drag {
        use super::*;

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        /// The host's report of an event at a cell of the view, counted from 1.
        fn at(code: u16, col: u16, row: u16) -> Vec<u8> {
            format!("\x1b[<{code};{col};{row}M").into_bytes()
        }

        fn release(col: u16, row: u16) -> Vec<u8> {
            format!("\x1b[<0;{col};{row}m").into_bytes()
        }

        const UP: u16 = 64;
        const DOWN: u16 = 65;

        fn scrolled(pane: u64, scroll: Scroll) -> Effect {
            Effect::Scroll {
                pane: PaneId(pane),
                scroll,
            }
        }

        fn write(pane: u64, bytes: &[u8]) -> Effect {
            Effect::Write {
                pane: PaneId(pane),
                bytes: bytes.to_vec(),
            }
        }

        fn one() -> State {
            State::new(VIEW, settings()).0
        }

        /// Panes 0 and 1 side by side, the latter focused.
        fn two() -> State {
            let mut state = one();
            read(&mut state, b"\x02c");
            state
        }

        fn modes(state: &mut State, pane: u64, modes: MouseModes) {
            update(state, Event::PaneMouse(PaneId(pane), modes));
        }

        #[test]
        fn the_wheel_scrolls_history_until_the_next_key() {
            let mut state = one();
            assert_eq!(read(&mut state, &at(DOWN, 1, 1)), []);
            let up = scrolled(0, Scroll::Lines(3));
            assert_eq!(read(&mut state, &at(UP, 1, 1)), [up]);
            let down = scrolled(0, Scroll::Lines(-3));
            assert_eq!(read(&mut state, &at(DOWN, 1, 1)), [down]);
            let effects = read(&mut state, b"k");
            assert_eq!(effects, [scrolled(0, Scroll::Stop), write(0, b"k")]);
        }

        #[test]
        fn the_wheel_focuses_the_pane_whose_history_it_scrolls() {
            let mut state = two();
            read(&mut state, b"\x02[");
            let effects = read(&mut state, &at(UP, 1, 1));
            assert_eq!(effects[0], scrolled(1, Scroll::Stop));
            assert_eq!(effects[1], scrolled(0, Scroll::Lines(3)));
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(0)));
        }

        #[test]
        fn the_wheel_goes_to_a_program_that_asks_without_focusing() {
            let mut state = two();
            let asks = MouseModes {
                reports: Reports::Clicks,
                sgr: true,
                wheel_keys: true,
                ..MouseModes::default()
            };
            modes(&mut state, 0, asks);
            let effects = read(&mut state, &at(UP, 2, 3));
            assert_eq!(effects, [write(0, b"\x1b[<64;2;3M")]);
        }

        #[test]
        fn the_wheel_is_arrows_on_the_alternate_screen() {
            for (app_cursor, code, bytes) in [
                (false, UP, b"\x1b[A\x1b[A\x1b[A"),
                (false, DOWN, b"\x1b[B\x1b[B\x1b[B"),
                (true, UP, b"\x1bOA\x1bOA\x1bOA"),
                (true, DOWN, b"\x1bOB\x1bOB\x1bOB"),
            ] {
                let mut state = two();
                let keys = MouseModes {
                    wheel_keys: true,
                    app_cursor,
                    ..MouseModes::default()
                };
                modes(&mut state, 0, keys);
                let effects = read(&mut state, &at(code, 1, 1));
                assert_eq!(effects, [write(0, bytes)]);
            }
        }

        #[test]
        fn dragging_selects_and_releasing_copies_and_goes_live() {
            let mut state = one();
            assert_eq!(read(&mut state, &at(0, 3, 2)), []);
            let from = Scroll::SelectFrom { col: 2, row: 1 };
            let to = Scroll::SelectTo { col: 4, row: 1 };
            let effects = read(&mut state, &at(32, 5, 2));
            assert_eq!(effects, [scrolled(0, from), scrolled(0, to)]);
            // Past the pane, not clamped.
            let to = Scroll::SelectTo { col: 59, row: 39 };
            assert_eq!(read(&mut state, &at(32, 60, 40)), [scrolled(0, to)]);
            let effects = read(&mut state, &release(60, 40));
            assert_eq!(effects, [scrolled(0, Scroll::Copy)]);
            assert_eq!(read(&mut state, b"k"), [write(0, b"k")]);
        }

        #[test]
        fn selecting_in_a_scrolled_pane_keeps_the_view() {
            for enter in [b"\x02[".to_vec(), at(UP, 1, 1)] {
                let mut state = one();
                read(&mut state, &enter);
                read(&mut state, &at(0, 1, 1));
                read(&mut state, &at(32, 5, 1));
                let effects = read(&mut state, &release(5, 1));
                assert_eq!(effects, [scrolled(0, Scroll::Yank)], "{enter:?}");
                assert!(state.keys.scrolling(), "{enter:?}");
            }
        }

        #[test]
        fn a_click_without_a_drag_copies_nothing() {
            let mut state = one();
            read(&mut state, &at(0, 1, 1));
            assert_eq!(read(&mut state, &release(1, 1)), []);
        }

        #[test]
        fn a_key_drops_the_selection_being_dragged() {
            let mut state = one();
            read(&mut state, &at(0, 1, 1));
            read(&mut state, &at(32, 5, 1));
            let effects = read(&mut state, b"k");
            assert_eq!(effects, [scrolled(0, Scroll::Stop), write(0, b"k")]);
            assert_eq!(read(&mut state, &at(32, 6, 1)), []);
            assert_eq!(read(&mut state, &release(6, 1)), []);
        }

        #[test]
        fn the_wheel_over_another_pane_drops_the_selection_being_dragged() {
            let mut state = two();
            read(&mut state, &at(0, 45, 1));
            read(&mut state, &at(32, 50, 1));
            let effects = read(&mut state, &at(UP, 1, 1));
            assert_eq!(effects[0], scrolled(1, Scroll::Stop));
            assert_eq!(effects[1], scrolled(0, Scroll::Lines(3)));
            assert_eq!(read(&mut state, &release(50, 1)), []);
            // Still browsing, so the next key returns the new pane to live output.
            let effects = read(&mut state, b"k");
            assert_eq!(effects, [scrolled(0, Scroll::Stop), write(0, b"k")]);
        }

        #[test]
        fn a_focus_change_before_the_drag_selects_nothing() {
            let mut state = two();
            read(&mut state, &at(0, 45, 1));
            read(&mut state, b"\x02h");
            assert_eq!(read(&mut state, &at(32, 50, 1)), []);
        }
    }

    mod workspaces {
        use super::*;

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        /// A session with pane 0 above and pane 1 below, which is focused.
        fn two() -> State {
            let (mut state, _) = State::new(VIEW, settings());
            read(&mut state, b"\x02J\x02c");
            state
        }

        fn drawn(state: &State) -> Effect {
            Effect::Draw(scene_of(state))
        }

        #[test]
        fn switching_only_draws() {
            let mut state = two();
            for input in [b"\x02K", b"\x02J", b"\x021"] {
                let effects = read(&mut state, input);
                assert_eq!(effects, [drawn(&state)], "{input:?}");
            }
        }

        #[test]
        fn the_last_workspace_only_draws() {
            let mut state = two();
            for active in [0, 1] {
                let effects = read(&mut state, b"\x02\t");
                assert_eq!(effects, [drawn(&state)]);
                assert_eq!(state.workspaces.position().0, active);
            }
        }

        #[test]
        fn a_moved_pane_splits_the_one_there() {
            let mut state = two();
            let effects = read(&mut state, b"\x02{");
            let resize = [(0, 40), (1, 39)].map(|(pane, cols)| Effect::Resize {
                pane: PaneId(pane),
                size: Size { cols, rows: 24 },
            });
            assert_eq!(effects[..2], resize);
            assert_eq!(effects[2..], [drawn(&state)]);
        }

        #[test]
        fn a_pane_exiting_in_a_hidden_workspace_draws_nothing() {
            let mut state = two();
            assert_eq!(update(&mut state, Event::PaneExited(PaneId(0))), []);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(1)));
        }

        #[test]
        fn closing_the_last_pane_here_but_not_elsewhere_keeps_the_session() {
            let mut state = two();
            let effects = read(&mut state, b"\x02x");
            assert_eq!(effects, [Effect::Close(PaneId(1)), drawn(&state)]);
            assert_eq!(state.workspaces.active().focused(), None);
            read(&mut state, b"\x02K");
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(0)));
        }

        #[test]
        fn typing_on_an_empty_workspace_is_dropped() {
            let (mut state, _) = State::new(VIEW, settings());
            read(&mut state, b"\x02J");
            assert_eq!(read(&mut state, b"ls\r"), []);
        }

        #[test]
        fn a_digit_after_a_switch_reaches_the_pane() {
            let mut state = two();
            let effects = read(&mut state, b"\x02K2");
            let write = Effect::Write {
                pane: PaneId(0),
                bytes: b"2".to_vec(),
            };
            assert_eq!(effects, [write, drawn(&state)]);
        }
    }

    mod focus {
        use super::*;

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        /// What the panes are told, as `(pane, focused)`.
        fn told(effects: &[Effect]) -> Vec<(u64, bool)> {
            let told = effects.iter().filter_map(|effect| match *effect {
                Effect::Focus { pane, focused } => Some((pane.0, focused)),
                _ => None,
            });
            told.collect()
        }

        /// A focused client with pane 0 left of pane 1, which has the focus.
        fn two() -> State {
            let (mut state, _) = State::new(VIEW, settings());
            read(&mut state, b"\x02c");
            update(&mut state, Event::HostFocus(true));
            state
        }

        #[test]
        fn the_pane_is_told_before_what_is_typed_next() {
            let mut state = two();
            let effects = read(&mut state, b"\x02hx");
            let focus = |pane, focused| Effect::Focus {
                pane: PaneId(pane),
                focused,
            };
            let write = Effect::Write {
                pane: PaneId(0),
                bytes: b"x".to_vec(),
            };
            assert_eq!(effects[..3], [focus(1, false), focus(0, true), write]);
        }

        #[test]
        fn a_click_is_told_after_the_focus_it_gives() {
            let mut state = two();
            let modes = MouseModes {
                reports: Reports::Clicks,
                sgr: true,
                ..MouseModes::default()
            };
            update(&mut state, Event::PaneMouse(PaneId(0), modes));
            let effects = read(&mut state, b"\x1b[<0;1;1M");
            assert_eq!(told(&effects), [(1, false), (0, true)]);
            assert!(matches!(effects[2], Effect::Write { .. }), "{effects:?}");
        }

        #[test]
        fn switching_workspaces_moves_the_focus() {
            let mut state = two();
            // The workspace below has no pane to tell.
            assert_eq!(told(&read(&mut state, b"\x02J")), [(1, false)]);
            assert_eq!(told(&read(&mut state, b"\x02c")), [(2, true)]);
            assert_eq!(told(&read(&mut state, b"\x02K")), [(2, false), (1, true)]);
        }

        #[test]
        fn a_pane_that_is_gone_is_told_nothing() {
            let mut state = two();
            assert_eq!(told(&read(&mut state, b"\x02x")), [(0, true)]);
            let effects = update(&mut state, Event::PaneExited(PaneId(0)));
            assert_eq!(told(&effects), []);
        }

        #[test]
        fn the_hosts_focus_is_the_panes() {
            let mut state = two();
            let lost = update(&mut state, Event::HostFocus(false));
            assert_eq!(told(&lost), [(1, false)]);
            assert_eq!(update(&mut state, Event::HostFocus(false)), []);
            // No pane has the focus, wherever it moves.
            assert_eq!(told(&read(&mut state, b"\x02h")), []);
            let regained = update(&mut state, Event::HostFocus(true));
            assert_eq!(told(&regained), [(0, true)]);
        }

        #[test]
        fn nothing_is_told_twice() {
            let mut state = two();
            assert_eq!(update(&mut state, Event::HostFocus(true)), []);
            assert_eq!(told(&read(&mut state, b"ls\x02z")), []);
            assert_eq!(told(&update(&mut state, Event::Attach(VIEW))), []);
        }
    }

    /// What the effects so far have built.
    #[derive(Debug, Clone, Default)]
    struct Model {
        panes: BTreeMap<u64, Size>,
        scene: Scene,
        exited: bool,
    }

    impl Model {
        fn apply(&mut self, effects: &[Effect], history: &[&Event]) {
            for (at, effect) in effects.iter().enumerate() {
                assert!(!self.exited, "after Exit: {history:?}");
                match effect {
                    Effect::Spawn { pane, size, .. } => {
                        assert_eq!(self.panes.insert(pane.0, *size), None, "{history:?}");
                    }
                    Effect::Write { pane, .. } | Effect::Paste { pane, .. } => {
                        assert!(self.panes.contains_key(&pane.0), "{history:?}");
                    }
                    Effect::Resize { pane, size } => {
                        let old = self.panes.insert(pane.0, *size);
                        assert!(old.is_some_and(|old| old != *size), "{history:?}");
                    }
                    Effect::Close(pane) => {
                        assert!(self.panes.remove(&pane.0).is_some(), "{history:?}");
                    }
                    Effect::Rerun { pane, size } => {
                        assert_eq!(self.panes.get(&pane.0), Some(size), "{history:?}");
                    }
                    Effect::Scroll { pane, .. } | Effect::Search { pane, .. } => {
                        assert!(self.panes.contains_key(&pane.0), "{history:?}");
                    }
                    Effect::Draw(scene) => {
                        assert_eq!(at, effects.len() - 1, "{history:?}");
                        assert_ne!(*scene, self.scene, "{history:?}");
                        self.scene = scene.clone();
                    }
                    Effect::Watch(pane) | Effect::Focus { pane, .. } => {
                        assert!(self.panes.contains_key(&pane.0), "{history:?}");
                    }
                    Effect::Bell | Effect::Detach | Effect::Reload => {}
                    Effect::Exit => self.exited = true,
                }
            }
        }

        fn check(&self, state: &State, history: &[&Event]) {
            let panes: BTreeMap<_, _> = sizes(&state.workspaces)
                .map(|(pane, size)| (pane.0, size))
                .collect();
            assert_eq!(self.panes, panes, "{history:?}");
            assert_eq!(self.exited, panes.is_empty(), "{history:?}");
            if !self.exited {
                assert_eq!(self.scene, scene_of(state), "{history:?}");
            }
        }
    }

    fn explore<'a>(
        state: &State,
        model: &Model,
        events: &'a [Event],
        depth: usize,
        history: &mut Vec<&'a Event>,
    ) {
        if depth == 0 {
            return;
        }
        for event in events {
            let (mut state, mut model) = (state.clone(), model.clone());
            history.push(event);
            if let Event::PaneExited(pane) = event {
                model.panes.remove(&pane.0);
            }
            let effects = update(&mut state, event.clone());
            model.apply(&effects, history);
            model.check(&state, history);
            explore(&state, &model, events, depth - 1, history);
            history.pop();
        }
    }

    #[test]
    fn effects_match_the_workspace_over_every_short_sequence() {
        // Width and vertical focus have tests of their own; adding inputs here
        // costs more time than they are worth.
        let inputs = [
            "a", "\x02", "c", "x", "\x02c", "\x02x", "\x02h", "\x02v", "\x02J", "\x02K", "\x02}",
            "\x02[",
        ];
        let mut events: Vec<_> = inputs
            .map(|input| Event::Input(input.into()))
            .into_iter()
            .collect();
        events.extend([VIEW, Size { cols: 20, rows: 9 }, Size::default()].map(Event::Resize));
        events.extend([0, 1, 2].map(|pane| Event::PaneExited(PaneId(pane))));

        let (state, effects) = State::new(VIEW, settings());
        let mut model = Model::default();
        model.apply(&effects, &[]);
        model.check(&state, &[]);
        explore(&state, &model, &events, 5, &mut Vec::new());
    }

    mod ended {
        use super::*;

        fn status(code: i32) -> Option<ExitStatus> {
            // A wait status, with the exit code above the signal.
            Some(ExitStatus::from_raw(code << 8))
        }

        fn end(state: &mut State, pane: u64) -> Vec<Effect> {
            update(state, Event::PaneEnded(PaneId(pane), status(1)))
        }

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        /// A session with the bar, two panes, and the second focused.
        fn two() -> State {
            let (mut state, _) = State::new(VIEW, Settings::default());
            read(&mut state, b"\x02c");
            state
        }

        fn names(state: &State) -> Vec<String> {
            let panes = &state.scene.bar.as_ref().unwrap().panes;
            panes.iter().map(|pane| pane.name.clone()).collect()
        }

        #[test]
        fn a_status_is_put_in_words() {
            assert_eq!(described(status(0)), "exited 0");
            assert_eq!(described(status(3)), "exited 3");
            let killed = Some(ExitStatus::from_raw(9));
            assert_eq!(described(killed), "killed by signal 9");
            assert_eq!(described(None), "ended");
        }

        #[test]
        fn a_focused_pane_stays_and_says_how_to_close_it() {
            let mut state = two();
            end(&mut state, 1);
            assert_eq!(state.workspaces.panes().count(), 2);
            assert_eq!(
                state.scene.notice,
                ["exited 1; Enter closes the pane", "ctrl-b a runs it again"]
            );
            assert!(state.scene.legacy_keys);
            assert_eq!(names(&state), ["shell", "exited 1"]);
        }

        #[test]
        fn the_notice_names_no_key_for_running_again_if_there_is_none() {
            let bindings = Bindings::new(Key::Char('\x02'), [(Key::Char('a'), None)]);
            let settings = Settings {
                bindings: bindings.unwrap(),
                ..Settings::default()
            };
            let (mut state, _) = State::new(VIEW, settings);
            end(&mut state, 0);
            assert_eq!(state.scene.notice, ["exited 1; Enter closes the pane"]);
        }

        #[test]
        fn the_status_goes_before_the_name() {
            let mut state = two();
            update(&mut state, Event::PaneTitle(PaneId(0), Some("make".into())));
            end(&mut state, 0);
            assert_eq!(names(&state), ["exited 1: make", "shell"]);
        }

        #[test]
        fn enter_alone_closes_it_and_other_input_is_dropped() {
            let mut state = two();
            end(&mut state, 1);
            for input in [&b"a"[..], b"ls\r", b"\x1b[200~b\r\x1b[201~"] {
                let effects = read(&mut state, input);
                let sent =
                    |effect: &Effect| matches!(effect, Effect::Write { .. } | Effect::Paste { .. });
                assert!(!effects.iter().any(sent), "{input:?}: {effects:?}");
                assert_eq!(state.workspaces.panes().count(), 2, "{input:?}");
            }
            let effects = read(&mut state, b"\r");
            assert_eq!(effects[0], Effect::Close(PaneId(1)));
            assert!(state.ended.is_empty());
            assert!(!state.scene.legacy_keys);
        }

        #[test]
        fn the_prefix_keys_still_work() {
            let mut state = two();
            end(&mut state, 1);
            read(&mut state, b"\x02h");
            assert!(!state.scene.legacy_keys);
            let effects = read(&mut state, b"\r");
            assert!(matches!(effects[0], Effect::Write { .. }), "{effects:?}");
            read(&mut state, b"\x02l\x02x");
            assert_eq!(state.workspaces.panes().count(), 1);
        }

        #[test]
        fn a_pane_behind_the_focus_is_marked() {
            let mut state = two();
            end(&mut state, 0);
            assert!(state.notice.is_empty());
            // It is in view, so only one out of sight keeps the mark.
            assert!(state.marks.is_empty());

            read(&mut state, b"\x02J");
            end(&mut state, 1);
            assert_eq!(state.marks.get(&PaneId(1)), Some(&Mark::Activity));
        }

        #[test]
        fn what_it_said_of_the_mouse_is_forgotten() {
            let mut state = two();
            let modes = MouseModes {
                sgr: true,
                ..MouseModes::default()
            };
            update(&mut state, Event::PaneMouse(PaneId(1), modes));
            end(&mut state, 1);
            update(&mut state, Event::PaneMouse(PaneId(1), modes));
            assert!(state.mouse.is_empty());
        }

        #[test]
        fn a_closed_pane_is_ignored() {
            let mut state = two();
            read(&mut state, b"\x02x");
            assert_eq!(end(&mut state, 1), []);
            assert!(state.ended.is_empty());
        }

        #[test]
        fn a_rerun_keeps_the_pane_and_its_name_but_not_its_title() {
            let mut state = two();
            update(&mut state, Event::HostFocus(true));
            read(&mut state, b"\x02,build\r");
            update(&mut state, Event::PaneTitle(PaneId(1), Some("make".into())));
            let (_, size) = sizes(&state.workspaces).nth(1).unwrap();
            end(&mut state, 1);
            let effects = read(&mut state, b"\x02a");
            let pane = PaneId(1);
            let focused = true;
            assert_eq!(
                effects[..2],
                [
                    Effect::Rerun { pane, size },
                    Effect::Focus { pane, focused }
                ]
            );
            assert!(state.ended.is_empty());
            assert!(state.titles.is_empty());
            assert!(state.scene.notice.is_empty());
            assert!(!state.scene.legacy_keys);
            assert_eq!(names(&state), ["shell", "build"]);
            let effects = read(&mut state, b"ls");
            assert!(matches!(effects[0], Effect::Write { .. }), "{effects:?}");
        }

        #[test]
        fn a_running_pane_is_not_run_again() {
            let mut state = two();
            let effects = read(&mut state, b"\x02a");
            let rerun = |effect: &Effect| matches!(effect, Effect::Rerun { .. });
            assert!(!effects.iter().any(rerun), "{effects:?}");
        }

        #[test]
        fn a_rerun_that_fails_leaves_the_pane_ended() {
            let mut state = two();
            end(&mut state, 1);
            read(&mut state, b"\x02a");
            let error = "could not start `make`: gone".to_string();
            update(&mut state, Event::RerunFailed(PaneId(1), error.clone()));
            assert_eq!(state.scene.notice, [error]);
            assert!(state.scene.legacy_keys);
            assert_eq!(names(&state), ["shell", "not started"]);

            read(&mut state, b"\x02x");
            update(&mut state, Event::RerunFailed(PaneId(1), "late".into()));
            assert!(state.ended.is_empty());
            assert!(state.notice.is_empty());
        }

        #[test]
        fn the_last_pane_keeps_the_session_alive() {
            let (mut state, _) = State::new(VIEW, settings());
            let effects = end(&mut state, 0);
            assert!(!effects.contains(&Effect::Exit), "{effects:?}");
            let effects = read(&mut state, b"\r");
            assert_eq!(effects.last(), Some(&Effect::Exit));
        }
    }

    mod bar {
        use super::*;
        use crate::server::render::BarMode;

        /// The height every pane has below a bar.
        const ROWS: u16 = VIEW.rows - 1;

        fn started(size: Size) -> (State, Vec<Effect>) {
            State::new(size, Settings::default())
        }

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        fn drawn(effects: &[Effect]) -> &Scene {
            match effects.last() {
                Some(Effect::Draw(scene)) => scene,
                other => panic!("{other:?}"),
            }
        }

        #[test]
        fn the_bar_names_the_session_of_the_settings() {
            for session in [None, Some("work".to_string())] {
                let settings = Settings {
                    session: session.clone(),
                    ..Settings::default()
                };
                let (_, effects) = State::new(VIEW, settings);
                assert_eq!(drawn(&effects).bar.as_ref().unwrap().session, session);
            }
        }

        #[test]
        fn the_bar_takes_the_bottom_row_from_the_panes() {
            let (mut state, effects) = started(VIEW);
            let size = Size { rows: ROWS, ..VIEW };
            let pane = PaneId(0);
            let from = None;
            let program = None;
            let spawn = Effect::Spawn {
                pane,
                size,
                from,
                program,
                keep: false,
            };
            assert_eq!(effects[0], spawn);
            let scene = drawn(&effects);
            assert_eq!(scene.view, Size { rows: ROWS, ..VIEW });
            let bar = scene.bar.as_ref().unwrap();
            assert_eq!((bar.active, bar.workspaces.len()), (0, 1));
            assert_eq!(bar.panes.len(), 1);
            assert_eq!(bar.mode, BarMode::Normal);
            assert_eq!(bar.help_key.as_deref(), Some("ctrl-b ?"));

            let rows = 30;
            let effects = update(&mut state, Event::Resize(Size { rows, ..VIEW }));
            let size = Size { rows: 29, ..VIEW };
            assert_eq!(effects[0], Effect::Resize { pane, size });
        }

        #[test]
        fn a_view_of_one_row_has_no_bar() {
            let (mut state, effects) = started(Size { rows: 1, ..VIEW });
            let size = Size { rows: 1, ..VIEW };
            let pane = PaneId(0);
            let from = None;
            let program = None;
            let spawn = Effect::Spawn {
                pane,
                size,
                from,
                program,
                keep: false,
            };
            assert_eq!(effects[0], spawn);
            assert_eq!(drawn(&effects).bar, None);

            // Two rows leave the panes as tall, and make room for the bar.
            let effects = update(&mut state, Event::Resize(Size { rows: 2, ..VIEW }));
            assert!(drawn(&effects).bar.is_some());
            assert_eq!(effects.len(), 1);
        }

        #[test]
        fn the_prefix_is_drawn_in_the_bar_with_its_hints() {
            let (mut state, effects) = started(VIEW);
            assert_eq!(drawn(&effects).bar.as_ref().unwrap().hints, []);

            let effects = read(&mut state, b"\x02");
            let bar = drawn(&effects).bar.as_ref().unwrap();
            assert_eq!(bar.mode, BarMode::Prefix);
            assert_eq!(bar.hints, Settings::default().bindings.hints());

            let effects = read(&mut state, b"c");
            assert_eq!(drawn(&effects).bar.as_ref().unwrap().hints, []);
        }

        #[test]
        fn an_empty_workspace_has_a_hint_with_or_without_the_bar() {
            for status_bar in [true, false] {
                let settings = Settings {
                    status_bar,
                    ..Settings::default()
                };
                let (mut state, effects) = State::new(VIEW, settings);
                assert_eq!(drawn(&effects).hint, [] as [&str; 0]);

                let effects = read(&mut state, b"\x02J");
                let hint = Settings::default().bindings.empty_hint();
                assert_eq!(drawn(&effects).hint, hint);

                let effects = read(&mut state, b"\x02K");
                assert_eq!(drawn(&effects).hint, [] as [&str; 0]);
            }
        }

        #[test]
        fn the_help_is_drawn_until_a_key_closes_it() {
            for settings in [Settings::default(), settings()] {
                let (mut state, _) = State::new(VIEW, settings);
                let effects = read(&mut state, b"\x02?");
                let help = drawn(&effects).help.as_ref().unwrap();
                assert!(!help.is_empty());
                let effects = read(&mut state, b"q");
                assert_eq!(effects.len(), 1);
                assert_eq!(drawn(&effects).help, None);
            }
        }

        fn titled(state: &mut State, pane: u64, title: Option<&str>) -> Vec<Effect> {
            let title = title.map(String::from);
            update(state, Event::PaneTitle(PaneId(pane), title))
        }

        /// The names in the bar, the focused one marked with `*`.
        fn names(effects: &[Effect]) -> Vec<String> {
            let panes = &drawn(effects).bar.as_ref().unwrap().panes;
            panes
                .iter()
                .map(|pane| {
                    let mark = if pane.focused { "*" } else { "" };
                    format!("{mark}{}", pane.name)
                })
                .collect()
        }

        #[test]
        fn the_bar_names_each_pane_after_its_title() {
            let (mut state, effects) = started(VIEW);
            assert_eq!(names(&effects), ["*shell"]);
            assert_eq!(names(&titled(&mut state, 0, Some("vim"))), ["*vim"]);
            assert_eq!(titled(&mut state, 0, Some("vim")), []);

            assert_eq!(names(&read(&mut state, b"\x02c")), ["vim", "*shell"]);
            // A title behind the focus is shown too.
            assert_eq!(
                names(&titled(&mut state, 0, Some("top"))),
                ["top", "*shell"]
            );
            // Every pane of a stack is named.
            assert_eq!(
                names(&read(&mut state, b"\x02v")),
                ["top", "shell", "*shell"]
            );
            let effects = titled(&mut state, 2, Some("log"));
            assert_eq!(names(&effects), ["top", "shell", "*log"]);
            let effects = read(&mut state, b"\x02k");
            assert_eq!(names(&effects), ["top", "*shell", "log"]);
            let effects = titled(&mut state, 0, None);
            assert_eq!(names(&effects), ["shell", "*shell", "log"]);
        }

        #[test]
        fn a_title_loses_control_characters_and_what_is_too_long() {
            let (mut state, _) = started(VIEW);
            let effects = titled(&mut state, 0, Some("a\x1b]0;\r\n\u{9b}b"));
            assert_eq!(names(&effects), ["*a]0;b"]);
            let effects = titled(&mut state, 0, Some(&"é".repeat(300)));
            assert_eq!(names(&effects), [format!("*{}", "é".repeat(256))]);
            assert_eq!(names(&titled(&mut state, 0, Some("\x07"))), ["*shell"]);
        }

        #[test]
        fn titles_are_forgotten_with_their_panes() {
            let (mut state, _) = started(VIEW);
            read(&mut state, b"\x02c");
            titled(&mut state, 1, Some("vim"));
            update(&mut state, Event::PaneExited(PaneId(1)));
            assert!(state.titles.is_empty());
            assert_eq!(titled(&mut state, 1, Some("late")), []);
            assert!(state.titles.is_empty());
        }

        #[test]
        fn a_name_shows_in_place_of_titles_until_cleared() {
            let (mut state, _) = started(VIEW);
            titled(&mut state, 0, Some("vim"));
            let effects = read(&mut state, b"\x02,");
            let prompt = drawn(&effects).prompt.as_ref().unwrap();
            assert_eq!((prompt.label, prompt.text.as_str()), ("Rename pane: ", ""));

            assert_eq!(names(&read(&mut state, b" web \r")), ["*web"]);
            assert_eq!(titled(&mut state, 0, Some("top")), []);
            assert_eq!(names(&read(&mut state, b"\x02,\r")), ["*top"]);
        }

        #[test]
        fn a_name_follows_its_pane_and_is_forgotten_with_it() {
            let (mut state, _) = started(VIEW);
            read(&mut state, b"\x02c\x02,web\r");
            let effects = read(&mut state, b"\x02}");
            assert_eq!(names(&effects), ["*web"]);
            update(&mut state, Event::PaneExited(PaneId(1)));
            assert!(state.pane_names.is_empty());
        }

        #[test]
        fn a_workspace_name_goes_with_its_workspace() {
            let (mut state, _) = started(VIEW);
            let effects = read(&mut state, b"\x02J\x02c\x02.");
            let prompt = drawn(&effects).prompt.as_ref().unwrap();
            assert_eq!(prompt.label, "Rename workspace: ");
            read(&mut state, b"logs\r");
            assert_eq!(state.workspace_names.len(), 1);
            // Emptied and then left, it is removed.
            read(&mut state, b"\x02x");
            assert_eq!(state.workspace_names.len(), 1);
            read(&mut state, b"\x02K");
            assert!(state.workspace_names.is_empty());
        }

        #[test]
        fn a_workspace_name_survives_the_removal_of_another() {
            let (mut state, _) = started(VIEW);
            read(&mut state, b"\x02J\x02c\x02J\x02c\x02.logs\r");
            // Empties the workspace above, which goes once it is left.
            read(&mut state, b"\x02K\x02x");
            let effects = read(&mut state, b"\x02K");
            let bar = drawn(&effects).bar.as_ref().unwrap();
            let names = bar.workspaces.iter().map(|at| at.name.as_deref());
            assert_eq!(names.collect::<Vec<_>>(), [None, Some("logs")]);
        }

        #[test]
        fn a_click_on_the_word_of_the_bar_focuses_nothing() {
            let (mut state, _) = started(VIEW);
            read(&mut state, b"\x02c");
            assert_eq!(click(&mut state, 0, 0), []);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(1)));
        }

        /// A press of `button` at column `col` of the bar, both from 0.
        fn click(state: &mut State, button: u8, col: u16) -> Vec<Effect> {
            let report = format!("\x1b[<{button};{};{}M", col + 1, VIEW.rows);
            read(state, report.as_bytes())
        }

        /// Two panes, the second focused. The bar reads
        /// `Workspace  1 │ 1 shell  2 shell `.
        fn two() -> State {
            let (mut state, _) = started(VIEW);
            read(&mut state, b"\x02s");
            state
        }

        /// The first column of the first pane's name in [`two`]'s bar.
        const FIRST: u16 = 14;

        fn focused(state: &State) -> Option<PaneId> {
            state.workspaces.active().focused()
        }

        #[test]
        fn a_click_on_a_pane_in_the_bar_focuses_it() {
            for col in [FIRST, 22] {
                let mut state = two();
                let effects = click(&mut state, 0, col);
                assert_eq!(effects, [Effect::Draw(state.scene.clone())], "{col}");
                assert_eq!(focused(&state), Some(PaneId(0)), "{col}");
                assert!(state.grab.is_none());
            }
            // The divider, the focused pane and past the last one.
            for col in [13, 23, 31, 32] {
                let mut state = two();
                assert_eq!(click(&mut state, 0, col), [], "{col}");
                assert_eq!(focused(&state), Some(PaneId(1)), "{col}");
            }
        }

        #[test]
        fn a_click_in_the_bar_on_a_pane_a_zoom_hides_ends_the_zoom() {
            let mut state = two();
            read(&mut state, b"\x02z");
            assert_eq!(click(&mut state, 0, 23), []);
            assert!(state.workspaces.active().is_zoomed());

            update(&mut state, Event::HostFocus(true));
            let effects = click(&mut state, 0, FIRST);
            let size = Size {
                cols: 39,
                rows: ROWS,
            };
            let resize = Effect::Resize {
                pane: PaneId(1),
                size,
            };
            let lost = Effect::Focus {
                pane: PaneId(1),
                focused: false,
            };
            let gained = Effect::Focus {
                pane: PaneId(0),
                focused: true,
            };
            let draw = Effect::Draw(state.scene.clone());
            assert_eq!(effects, [resize, lost, gained, draw]);
            assert!(!state.workspaces.active().is_zoomed());
        }

        #[test]
        fn a_click_in_the_bar_leaves_the_history_being_read() {
            let mut state = two();
            read(&mut state, b"\x02[");
            let effects = click(&mut state, 0, FIRST);
            let stop = Effect::Scroll {
                pane: PaneId(1),
                scroll: Scroll::Stop,
            };
            assert_eq!(effects, [stop, Effect::Draw(state.scene.clone())]);
            assert_eq!(focused(&state), Some(PaneId(0)));
            assert!(!state.keys.scrolling());
        }

        #[test]
        fn a_click_in_the_bar_does_nothing_over_the_hints_or_the_prompt() {
            for input in [&b"\x02"[..], b"\x02[/"] {
                let mut state = two();
                read(&mut state, input);
                let effects = click(&mut state, 0, FIRST);
                assert!(matches!(effects[..], [] | [Effect::Draw(_)]), "{effects:?}");
                assert_eq!(focused(&state), Some(PaneId(1)), "{input:?}");
            }
        }

        #[test]
        fn only_the_left_button_acts_on_the_bar() {
            for button in [1, 2, 64, 65] {
                let mut state = two();
                assert_eq!(click(&mut state, button, FIRST), [], "{button}");
                assert_eq!(focused(&state), Some(PaneId(1)), "{button}");
            }
        }

        /// Two workspaces of one pane each, the second active. The bar reads
        /// `Workspace  1  2 `.
        fn two_workspaces() -> State {
            let (mut state, _) = started(VIEW);
            read(&mut state, b"\x02J");
            read(&mut state, b"\x02c");
            state
        }

        fn active(state: &State) -> usize {
            state.workspaces.position().0
        }

        #[test]
        fn a_click_on_a_workspace_in_the_bar_switches_to_it() {
            for col in [10, 12] {
                let mut state = two_workspaces();
                update(&mut state, Event::HostFocus(true));
                let effects = click(&mut state, 0, col);
                let lost = Effect::Focus {
                    pane: PaneId(1),
                    focused: false,
                };
                let gained = Effect::Focus {
                    pane: PaneId(0),
                    focused: true,
                };
                // No pane changes size.
                let watch = Effect::Watch(PaneId(1));
                let draw = Effect::Draw(state.scene.clone());
                assert_eq!(effects, [lost, gained, watch, draw], "{col}");
                assert_eq!(active(&state), 0, "{col}");
            }
        }

        #[test]
        fn a_click_on_a_workspace_leaves_the_history_being_read() {
            let mut state = two_workspaces();
            read(&mut state, b"\x02[");
            let effects = click(&mut state, 0, 10);
            let stop = Effect::Scroll {
                pane: PaneId(1),
                scroll: Scroll::Stop,
            };
            let watch = Effect::Watch(PaneId(1));
            let draw = Effect::Draw(state.scene.clone());
            assert_eq!(effects, [stop, watch, draw]);
            assert!(!state.keys.scrolling());
        }

        #[test]
        fn a_click_on_the_active_workspace_changes_nothing() {
            let mut state = two_workspaces();
            read(&mut state, b"\x02[");
            assert_eq!(click(&mut state, 0, 13), []);
            assert_eq!(active(&state), 1);
            assert!(state.keys.scrolling());
        }
    }
}

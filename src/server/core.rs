//! The session: what client input and pane exits do to the panes. Pure: it
//! returns [`Effect`]s for others to carry out.

mod bindings;
mod keys;

use std::time::Duration;

pub use bindings::{Bindings, Command, Key};
use keys::{Action, Keys};

use crate::layout::{PaneId, Width, Workspace, Workspaces};
use crate::server::render::Scene;
use crate::term::{Paste, Scroll, Size};

/// What the user can choose about a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub bindings: Bindings,
    /// The width a new column opens at.
    pub column_width: Width,
    /// Cells a column grows or shrinks by at a time.
    pub resize_step: u8,
    /// How long the strip takes to slide; zero means it jumps.
    pub animation: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bindings: Bindings::default(),
            column_width: Width::Half,
            resize_step: 5,
            animation: Duration::from_millis(150),
        }
    }
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Bytes read from the client's terminal.
    Input(Vec<u8>),
    /// A client took over, with a terminal of this size.
    Attach(Size),
    /// The client's terminal has this size now.
    Resize(Size),
    /// The pane's program ended, or could not be started.
    PaneExited(PaneId),
}

/// Something to be done, in the order returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Spawn {
        pane: PaneId,
        size: Size,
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
    /// Moves through the pane's history.
    Scroll {
        pane: PaneId,
        scroll: Scroll,
    },
    Draw(Scene),
    Detach,
    /// The last pane is gone.
    Exit,
}

#[derive(Debug, Clone)]
pub struct State {
    workspaces: Workspaces,
    keys: Keys,
    column_width: Width,
    resize_step: u8,
    /// The id of the next pane to open.
    next: u64,
    /// The scene last sent to be drawn.
    scene: Scene,
}

impl State {
    /// A session with one pane, and the effects that start it.
    pub fn new(size: Size, settings: Settings) -> (Self, Vec<Effect>) {
        let mut state = Self {
            workspaces: Workspaces::new(size.cols, size.rows),
            keys: Keys::new(settings.bindings),
            column_width: settings.column_width,
            resize_step: settings.resize_step,
            next: 0,
            scene: Scene::default(),
        };
        let mut effects = Vec::new();
        state.open(&mut effects);
        state.draw(&mut effects);
        (state, effects)
    }

    /// Opens a pane right of the focused one.
    fn open(&mut self, effects: &mut Vec<Effect>) {
        let pane = PaneId(self.next);
        self.next += 1;
        let width = self.column_width;
        self.workspaces
            .change(|workspace| workspace.open(pane, width));
        effects.extend(
            sizes(&self.workspaces)
                .find(|&(id, _)| id == pane)
                .map(|(pane, size)| Effect::Spawn { pane, size }),
        );
    }

    /// Opens a pane below the focused one, if its column has room.
    fn open_below(&mut self, effects: &mut Vec<Effect>) {
        let pane = PaneId(self.next);
        self.resize(effects, |workspaces| {
            workspaces.change(|workspace| workspace.open_below(pane));
        });
        if let Some((pane, size)) = sizes(&self.workspaces).find(|&(id, _)| id == pane) {
            self.next += 1;
            effects.push(Effect::Spawn { pane, size });
        }
    }

    fn run(&mut self, effects: &mut Vec<Effect>, command: Command) {
        match command {
            Command::Open => self.open(effects),
            Command::OpenBelow => self.open_below(effects),
            Command::Close => {
                if let Some(pane) = self.workspaces.active().focused() {
                    effects.push(Effect::Close(pane));
                    self.close(effects, pane);
                }
            }
            Command::FocusLeft => _ = self.workspaces.change(Workspace::focus_left),
            Command::FocusRight => _ = self.workspaces.change(Workspace::focus_right),
            Command::FocusUp => _ = self.workspaces.change(Workspace::focus_up),
            Command::FocusDown => _ = self.workspaces.change(Workspace::focus_down),
            // Switching and moving change no pane's size.
            Command::WorkspaceUp => _ = self.workspaces.switch_up(),
            Command::WorkspaceDown => _ = self.workspaces.switch_down(),
            Command::Workspace(at) => _ = self.workspaces.switch_to(at),
            Command::MoveColumnUp => _ = self.workspaces.move_column_up(),
            Command::MoveColumnDown => _ = self.workspaces.move_column_down(),
            Command::CycleWidth => self.resize(effects, |workspaces| {
                workspaces.change(|workspace| workspace.cycle_width());
            }),
            Command::Shrink => self.adjust_width(effects, -i16::from(self.resize_step)),
            Command::Grow => self.adjust_width(effects, i16::from(self.resize_step)),
            Command::Detach => effects.push(Effect::Detach),
            Command::Scroll(scroll) => {
                if let Some(pane) = self.workspaces.active().focused() {
                    effects.push(Effect::Scroll { pane, scroll });
                }
            }
        }
    }

    /// Makes the focused column `cells` wider, or narrower if negative.
    fn adjust_width(&mut self, effects: &mut Vec<Effect>, cells: i16) {
        self.resize(effects, |workspaces| {
            workspaces.change(|workspace| workspace.adjust_width(cells));
        });
    }

    /// Removes `pane`, resizing those left in its column and ending the session
    /// if it was the last.
    fn close(&mut self, effects: &mut Vec<Effect>, pane: PaneId) {
        let mut closed = false;
        self.resize(effects, |workspaces| closed = workspaces.close(pane));
        if closed && self.workspaces.is_empty() {
            effects.push(Effect::Exit);
        }
    }

    /// Fits the session to a client of this size.
    fn set_view(&mut self, effects: &mut Vec<Effect>, size: Size) {
        self.resize(effects, |workspaces| {
            workspaces.set_view(size.cols, size.rows);
        });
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

    /// Ends `effects` with the new scene, if there is one to show.
    fn draw(&mut self, effects: &mut Vec<Effect>) {
        if self.workspaces.is_empty() {
            return;
        }
        let scene = Scene::from(self.workspaces.active());
        if scene != self.scene {
            self.scene = scene.clone();
            effects.push(Effect::Draw(scene));
        }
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

/// Advances the session by one event. Nothing happens after [`Effect::Exit`].
pub fn update(state: &mut State, event: Event) -> Vec<Effect> {
    let mut effects = Vec::new();
    // The session has ended.
    if state.workspaces.is_empty() {
        return effects;
    }
    match event {
        Event::Input(bytes) => {
            for action in state.keys.feed(&bytes) {
                match action {
                    Action::Send(bytes) => {
                        if let Some(pane) = state.workspaces.active().focused() {
                            effects.push(Effect::Write { pane, bytes });
                        }
                    }
                    Action::Run(command) => state.run(&mut effects, command),
                    Action::Paste(part) => {
                        if let Some(pane) = state.workspaces.active().focused() {
                            effects.push(Effect::Paste { pane, part });
                        }
                    }
                }
                // Nothing is left to act on after `Exit`.
                if state.workspaces.is_empty() {
                    break;
                }
            }
        }
        Event::Attach(size) => {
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
    }
    state.draw(&mut effects);
    effects
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const VIEW: Size = Size { cols: 80, rows: 24 };
    const HALF: Size = Size { cols: 39, rows: 24 };

    mod lifecycle {
        use super::*;

        fn drawn(state: &State) -> Effect {
            Effect::Draw(Scene::from(state.workspaces.active()))
        }

        #[test]
        fn starts_with_one_pane() {
            let (state, effects) = State::new(VIEW, Settings::default());
            let spawn = Effect::Spawn {
                pane: PaneId(0),
                size: HALF,
            };
            assert_eq!(effects, [spawn, drawn(&state)]);
        }

        #[test]
        fn input_goes_to_the_focused_pane() {
            let (mut state, _) = State::new(VIEW, Settings::default());
            let effects = update(&mut state, Event::Input(b"ls\r".to_vec()));
            let write = Effect::Write {
                pane: PaneId(0),
                bytes: b"ls\r".to_vec(),
            };
            assert_eq!(effects, [write]);
        }

        #[test]
        fn a_paste_goes_to_the_focused_pane() {
            let (mut state, _) = State::new(VIEW, Settings::default());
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
            let (mut state, _) = State::new(VIEW, Settings::default());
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
        fn a_paste_is_not_carried_to_the_next_pane() {
            let (mut state, _) = State::new(VIEW, Settings::default());
            update(&mut state, Event::Input(b"\x02c\x1b[200~a".to_vec()));
            update(&mut state, Event::PaneExited(PaneId(1)));
            let effects = update(&mut state, Event::Input(b"b\x1b[201~".to_vec()));
            assert_eq!(effects, []);
        }

        #[test]
        fn resizing_the_view_resizes_every_pane() {
            let (mut state, _) = State::new(VIEW, Settings::default());
            for _ in 0..2 {
                state.open(&mut Vec::new());
            }
            let size = Size {
                cols: 100,
                rows: 30,
            };
            let effects = update(&mut state, Event::Resize(size));
            let resized = [0, 1, 2].map(|pane| Effect::Resize {
                pane: PaneId(pane),
                size: Size { cols: 49, rows: 30 },
            });
            assert_eq!(effects[..3], resized);
            assert_eq!(effects[3..], [drawn(&state)]);
            assert_eq!(update(&mut state, Event::Resize(size)), []);
        }

        #[test]
        fn an_exited_pane_loses_its_column() {
            let (mut state, _) = State::new(VIEW, Settings::default());
            state.open(&mut Vec::new());
            state.draw(&mut Vec::new());
            let effects = update(&mut state, Event::PaneExited(PaneId(0)));
            assert_eq!(effects, [drawn(&state)]);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(1)));
        }

        #[test]
        fn an_exit_out_of_view_draws_the_new_strip() {
            let (mut state, _) = State::new(VIEW, Settings::default());
            for _ in 0..3 {
                state.open(&mut Vec::new());
            }
            state.draw(&mut Vec::new());
            let effects = update(&mut state, Event::PaneExited(PaneId(0)));
            assert_eq!(effects, [drawn(&state)]);
        }

        #[test]
        fn the_last_exit_ends_the_session() {
            let (mut state, _) = State::new(VIEW, Settings::default());
            let exited = Event::PaneExited(PaneId(0));
            assert_eq!(update(&mut state, exited.clone()), [Effect::Exit]);
            assert_eq!(update(&mut state, exited), []);
            assert_eq!(update(&mut state, Event::Input(b"a".to_vec())), []);
        }

        #[test]
        fn an_empty_workspace_draws_no_panes() {
            let (mut state, _) = State::new(VIEW, Settings::default());
            assert!(state.workspaces.switch_down());
            let mut effects = Vec::new();
            state.draw(&mut effects);
            let scene = Scene {
                view: VIEW,
                workspace: 1,
                ..Scene::default()
            };
            assert_eq!(effects, [Effect::Draw(scene)]);
        }

        #[test]
        fn an_unknown_pane_is_ignored() {
            let (mut state, _) = State::new(VIEW, Settings::default());
            assert_eq!(update(&mut state, Event::PaneExited(PaneId(9))), []);
        }
    }

    mod commands {
        use super::*;

        /// A session that has read `input`, and the effects of reading it.
        fn after(input: &[u8]) -> (State, Vec<Effect>) {
            let (mut state, _) = State::new(VIEW, Settings::default());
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
            Effect::Draw(Scene::from(state.workspaces.active()))
        }

        #[test]
        fn open_spawns_a_focused_pane_without_resizing() {
            let (state, effects) = after(b"\x02c");
            let spawn = Effect::Spawn {
                pane: PaneId(1),
                size: HALF,
            };
            assert_eq!(effects, [spawn, drawn(&state)]);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(1)));
        }

        #[test]
        fn close_removes_the_focused_pane_without_resizing() {
            let (mut state, _) = after(b"\x02c");
            let effects = update(&mut state, Event::Input(b"\x02x".to_vec()));
            assert_eq!(effects, [Effect::Close(PaneId(1)), drawn(&state)]);
            assert_eq!(update(&mut state, Event::PaneExited(PaneId(1))), []);
        }

        /// The effect that gives `pane` a height, at the default width.
        fn resized(pane: u64, rows: u16) -> Effect {
            Effect::Resize {
                pane: PaneId(pane),
                size: Size { rows, ..HALF },
            }
        }

        #[test]
        fn open_below_resizes_only_the_stack() {
            let (mut state, _) = after(b"\x02c");
            let effects = update(&mut state, Event::Input(b"\x02v".to_vec()));
            let spawn = Effect::Spawn {
                pane: PaneId(2),
                size: Size { rows: 11, ..HALF },
            };
            assert_eq!(effects, [resized(1, 12), spawn, drawn(&state)]);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(2)));
        }

        #[test]
        fn open_below_without_room_does_nothing() {
            let (mut state, _) = State::new(Size { cols: 80, rows: 2 }, Settings::default());
            let effects = update(&mut state, Event::Input(b"\x02v".to_vec()));
            assert_eq!(effects, []);
            assert_eq!(state.next, 1);
        }

        #[test]
        fn closing_or_exiting_in_a_stack_resizes_the_survivor() {
            let (mut state, _) = after(b"\x02v");
            let effects = update(&mut state, Event::Input(b"\x02x".to_vec()));
            let close = Effect::Close(PaneId(1));
            assert_eq!(effects, [close, resized(0, 24), drawn(&state)]);

            let (mut state, _) = after(b"\x02v");
            let effects = update(&mut state, Event::PaneExited(PaneId(0)));
            assert_eq!(effects, [resized(1, 24), drawn(&state)]);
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
        fn width_commands_resize_only_the_focused_pane() {
            let (mut state, _) = after(b"\x02c");
            let cases: [(&[u8], u16); 3] = [(b"\x02=", 44), (b"\x02-", 39), (b"\x02r", 53)];
            for (input, cols) in cases {
                let effects = update(&mut state, Event::Input(input.to_vec()));
                let resize = Effect::Resize {
                    pane: PaneId(1),
                    size: Size { cols, rows: 24 },
                };
                assert_eq!(effects, [resize, drawn(&state)], "{input:?}");
            }
        }

        fn scrolled(pane: u64, scroll: Scroll) -> Effect {
            Effect::Scroll {
                pane: PaneId(pane),
                scroll,
            }
        }

        #[test]
        fn scroll_keys_move_the_focused_pane_without_drawing() {
            let (_, effects) = after(b"\x02[kx");
            let expected = [scrolled(0, Scroll::Start), scrolled(0, Scroll::LineUp)];
            assert_eq!(effects, expected);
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
        fn settings_give_the_keys_width_and_step() {
            let settings = Settings {
                bindings: Bindings::new(Key::Char('\x01'), []).unwrap(),
                column_width: Width::Full,
                resize_step: 10,
                animation: Duration::ZERO,
            };
            let (mut state, effects) = State::new(VIEW, settings);
            let spawn = Effect::Spawn {
                pane: PaneId(0),
                size: VIEW,
            };
            assert_eq!(effects[0], spawn);
            let cases: [(&[u8], u16); 2] = [(b"\x01-", 70), (b"\x01=", 80)];
            for (input, cols) in cases {
                let effects = update(&mut state, Event::Input(input.to_vec()));
                let resize = Effect::Resize {
                    pane: PaneId(0),
                    size: Size { cols, rows: 24 },
                };
                assert_eq!(effects, [resize, drawn(&state)], "{input:?}");
            }
        }

        #[test]
        fn detach_leaves_the_panes_running() {
            let (state, effects) = after(b"\x02d");
            assert_eq!(effects, [Effect::Detach]);
            assert_eq!(state.workspaces.active().focused(), Some(PaneId(0)));
        }
    }

    mod workspaces {
        use super::*;

        fn read(state: &mut State, input: &[u8]) -> Vec<Effect> {
            update(state, Event::Input(input.to_vec()))
        }

        /// A session with pane 0 above and pane 1 below, which is focused.
        fn two() -> State {
            let (mut state, _) = State::new(VIEW, Settings::default());
            read(&mut state, b"\x02J\x02c");
            state
        }

        fn drawn(state: &State) -> Effect {
            Effect::Draw(Scene::from(state.workspaces.active()))
        }

        #[test]
        fn switching_and_moving_only_draw() {
            let mut state = two();
            for input in [b"\x02K", b"\x02J", b"\x02{", b"\x02}", b"\x021"] {
                let effects = read(&mut state, input);
                assert_eq!(effects, [drawn(&state)], "{input:?}");
            }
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
            let (mut state, _) = State::new(VIEW, Settings::default());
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
                    Effect::Spawn { pane, size } => {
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
                    Effect::Scroll { pane, .. } => {
                        assert!(self.panes.contains_key(&pane.0), "{history:?}");
                    }
                    Effect::Draw(scene) => {
                        assert_eq!(at, effects.len() - 1, "{history:?}");
                        assert_ne!(*scene, self.scene, "{history:?}");
                        self.scene = scene.clone();
                    }
                    Effect::Detach => {}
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
                assert_eq!(
                    self.scene,
                    Scene::from(state.workspaces.active()),
                    "{history:?}"
                );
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

        let (state, effects) = State::new(VIEW, Settings::default());
        let mut model = Model::default();
        model.apply(&effects, &[]);
        model.check(&state, &[]);
        explore(&state, &model, &events, 5, &mut Vec::new());
    }
}

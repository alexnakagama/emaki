//! Splits client input into bytes for the pane, commands after the prefix,
//! mouse reports, and pasted text, in which there are no keys.
//!
//! A key split across reads is not reassembled, so that `Esc` needs no timer.
//! The same goes for the marker that starts a paste. The one that ends it is
//! reassembled, as it always follows, and so is a mouse report past `ESC[<`.

use super::bindings::{Bindings, Command, Key, Program};
use super::kitty;
use super::mouse::{self, Kind, Mouse, Read};
use crate::server::render::BarMode;
use crate::term::{Paste, Scroll};

const ESC: u8 = 0x1b;
/// What the host terminal puts around pasted text.
const PASTE_START: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";
/// What a mouse report starts with.
const MOUSE_START: &[u8] = b"\x1b[<";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Action {
    Send(Vec<u8>),
    Run(Command),
    /// Open a pane running the program of a key.
    Launch(Program),
    Paste(Paste),
    Mouse(Mouse),
    /// Look for the text in the history.
    Search(String),
    /// Name it with the text, or forget its name if that is empty.
    Rename(Rename, String),
}

/// What a name is being typed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rename {
    Pane,
    Workspace,
}

#[derive(Debug, Clone, Copy, Default)]
enum Mode {
    #[default]
    Normal,
    Prefix,
    Repeat,
    /// Keys move through the history; none reaches the pane.
    Scroll,
    /// Keys write the text to look for, from scroll mode.
    Search,
    /// Keys write a name.
    Rename(Rename),
    /// The mouse moved through the history; the next key returns to live
    /// output and is then read as usual.
    Browse,
    /// The help is shown; the next key or press closes it and goes nowhere.
    Help,
}

/// Where the text of the current paste goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pasting {
    Pane,
    Nowhere,
}

/// The prefix and paste state, which lasts from one read to the next.
#[derive(Debug, Clone, Default)]
pub(super) struct Keys {
    bindings: Bindings,
    mode: Mode,
    /// `Some` from the start of a paste to its end.
    pasting: Option<Pasting>,
    /// What may be the start of the marker that ends the paste, or a mouse
    /// report that is not all here.
    held: Vec<u8>,
    /// The text typed at the open prompt.
    query: String,
}

impl Keys {
    pub(super) fn new(bindings: Bindings) -> Keys {
        Keys {
            bindings,
            ..Keys::default()
        }
    }

    /// Changes the keys, keeping what is being typed and the mode.
    pub(super) fn rebind(&mut self, bindings: Bindings) {
        self.bindings = bindings;
    }

    /// What `input` asks for, in order. Adjacent bytes to send are merged.
    pub(super) fn feed(&mut self, input: &[u8]) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut joined = std::mem::take(&mut self.held);
        joined.extend_from_slice(input);
        let mut input = joined.as_slice();
        while !input.is_empty() {
            if let Some(pasting) = self.pasting {
                input = self.paste(&mut actions, pasting, input);
                continue;
            }
            let paste = find(input, PASTE_START);
            match find(input, MOUSE_START) {
                Some(at) if paste.is_none_or(|paste| at < paste) => {
                    self.keys(&mut actions, &input[..at]);
                    input = self.mouse(&mut actions, &input[at..]);
                }
                _ => {
                    let Some(at) = paste else {
                        self.keys(&mut actions, input);
                        break;
                    };
                    self.keys(&mut actions, &input[..at]);
                    self.start_paste(&mut actions);
                    input = &input[at + PASTE_START.len()..];
                }
            }
        }
        actions
    }

    /// Takes the mouse report at the start of `input` and returns what follows.
    fn mouse<'a>(&mut self, actions: &mut Vec<Action>, input: &'a [u8]) -> &'a [u8] {
        // Like a paste, the mouse is not the key a prefix or a repeat waits for.
        if matches!(self.mode, Mode::Prefix | Mode::Repeat) {
            self.mode = Mode::Normal;
        }
        let used = match mouse::read(input) {
            Read::Report(mouse, used) => {
                // The wheel is reported as a press too. Releases, drags and
                // bare motion leave the help and a rename open.
                let pressed = matches!(
                    mouse.kind(),
                    Kind::Press(_) | Kind::WheelUp | Kind::WheelDown
                );
                if pressed && (self.helping() || self.renaming().is_some()) {
                    self.mode = Mode::Normal;
                } else {
                    actions.push(Action::Mouse(mouse));
                }
                used
            }
            Read::Partial => {
                self.held = input.to_vec();
                input.len()
            }
            Read::Invalid(used) => used,
        };
        &input[used..]
    }

    fn start_paste(&mut self, actions: &mut Vec<Action>) {
        self.stop_browsing(actions);
        // In scroll mode and at a prompt, as for unbound keys, nothing reaches
        // the pane.
        self.pasting = Some(
            if matches!(self.mode, Mode::Scroll | Mode::Search | Mode::Rename(_)) {
                Pasting::Nowhere
            } else {
                self.mode = Mode::Normal;
                actions.push(Action::Paste(Paste::Start));
                Pasting::Pane
            },
        );
    }

    /// Takes pasted text from `input` and returns what follows the paste.
    fn paste<'a>(
        &mut self,
        actions: &mut Vec<Action>,
        pasting: Pasting,
        input: &'a [u8],
    ) -> &'a [u8] {
        let end = find(input, PASTE_END);
        let (text, rest) = match end {
            Some(at) => (&input[..at], &input[at + PASTE_END.len()..]),
            None => {
                let partial = (1..PASTE_END.len())
                    .rev()
                    .find(|&len| input.ends_with(&PASTE_END[..len]));
                let (text, held) = input.split_at(input.len() - partial.unwrap_or(0));
                self.held = held.to_vec();
                (text, &input[input.len()..])
            }
        };
        if end.is_some() {
            self.pasting = None;
        }
        if pasting == Pasting::Pane {
            if !text.is_empty() {
                actions.push(Action::Paste(Paste::Text(text.to_vec())));
            }
            if end.is_some() {
                actions.push(Action::Paste(Paste::End));
            }
        }
        rest
    }

    /// Reads `input`, which holds no paste, as keys.
    fn keys(&mut self, actions: &mut Vec<Action>, mut input: &[u8]) {
        while !input.is_empty() {
            let kitty = kitty::read(input);
            // Letting go of a key is not the next one: `Ctrl-b` must not end
            // its own prefix.
            if let Some((kitty::Read::Silent, used)) = kitty
                && !matches!(self.mode, Mode::Normal)
            {
                input = &input[used..];
                continue;
            }
            self.stop_browsing(actions);
            let used = match kitty {
                Some((kitty::Read::Legacy(bytes), used)) if !matches!(self.mode, Mode::Normal) => {
                    // Nothing is taken from a key that is to be read again.
                    match self.key(actions, &bytes) {
                        0 => 0,
                        _ => used,
                    }
                }
                _ => self.key(actions, input),
            };
            input = &input[used..];
        }
    }

    /// Reads the key at the start of a non-empty `input`, or in normal mode all
    /// up to the prefix, and returns how much it took.
    fn key(&mut self, actions: &mut Vec<Action>, input: &[u8]) -> usize {
        let prefix = self.bindings.prefix();
        let first = input[0];
        match self.mode {
            Mode::Normal => match find_prefix(input, prefix) {
                Some((0, used)) => {
                    self.mode = Mode::Prefix;
                    used
                }
                found => {
                    let end = found.map_or(input.len(), |(at, _)| at);
                    send(actions, &input[..end]);
                    end
                }
            },
            Mode::Prefix if first == prefix => {
                self.mode = Mode::Normal;
                send(actions, &[prefix]);
                1
            }
            Mode::Prefix => match self.binding(input) {
                Some((command, used)) => {
                    self.run(actions, command);
                    used
                }
                None => {
                    self.mode = Mode::Normal;
                    match self.program(input) {
                        Some((program, used)) => {
                            actions.push(Action::Launch(program));
                            used
                        }
                        None => key_len(input),
                    }
                }
            },
            Mode::Repeat => match self.binding(input) {
                Some((command, used)) if command.repeats() => {
                    self.run(actions, command);
                    used
                }
                // Read again as ordinary input.
                _ => {
                    self.mode = Mode::Normal;
                    0
                }
            },
            Mode::Scroll | Mode::Search if first == prefix => {
                actions.push(Action::Run(Command::Scroll(Scroll::Stop)));
                self.mode = Mode::Prefix;
                1
            }
            // There is no history to leave.
            Mode::Rename(_) if first == prefix => {
                self.mode = Mode::Prefix;
                1
            }
            Mode::Scroll if first == b'/' => {
                self.mode = Mode::Search;
                self.query.clear();
                1
            }
            Mode::Scroll => match scroll_binding(input) {
                Some((scroll, used)) => {
                    self.run(actions, Command::Scroll(scroll));
                    used
                }
                None => key_len(input),
            },
            Mode::Search | Mode::Rename(_) => self.edit_query(actions, input),
            Mode::Help => {
                self.mode = Mode::Normal;
                key_len(input)
            }
            Mode::Browse => unreachable!("left before the key is read"),
        }
    }

    /// Takes the key at the start of `input` as typed at the open prompt, and
    /// returns its length.
    fn edit_query(&mut self, actions: &mut Vec<Action>, input: &[u8]) -> usize {
        let used = key_len(input);
        let renaming = self.renaming();
        // The search prompt is opened from scroll mode.
        let left = match renaming {
            Some(_) => Mode::Normal,
            None => Mode::Scroll,
        };
        match input {
            // With more after it, `Esc` starts another key.
            [ESC] => self.mode = left,
            [b'\r', ..] => {
                self.mode = left;
                match renaming {
                    Some(target) => {
                        let name = std::mem::take(&mut self.query);
                        actions.push(Action::Rename(target, name));
                    }
                    None if !self.query.is_empty() => {
                        actions.push(Action::Search(std::mem::take(&mut self.query)));
                    }
                    None => {}
                }
            }
            // Backspace, as `DEL` or `Ctrl-h`.
            [0x7f | 0x08, ..] => {
                if self.query.pop().is_none() {
                    self.mode = left;
                }
            }
            // `Ctrl-u`.
            [0x15, ..] => self.query.clear(),
            _ => {
                if let Ok(key) = std::str::from_utf8(&input[..used])
                    && !key.contains(char::is_control)
                {
                    self.query.push_str(key);
                }
            }
        }
        used
    }

    /// The text typed at the open prompt, for a search or a name.
    pub(super) fn prompt(&self) -> Option<&str> {
        matches!(self.mode, Mode::Search | Mode::Rename(_)).then_some(self.query.as_str())
    }

    /// What the open prompt names, unless it is closed or searches.
    pub(super) fn renaming(&self) -> Option<Rename> {
        match self.mode {
            Mode::Rename(target) => Some(target),
            _ => None,
        }
    }

    /// Returns to live output if the mouse had moved away from it, before a key
    /// or a paste is read.
    fn stop_browsing(&mut self, actions: &mut Vec<Action>) {
        if matches!(self.mode, Mode::Browse) {
            self.run(actions, Command::Scroll(Scroll::Stop));
        }
    }

    /// Enters browse mode, unless the history is already being read. True if it
    /// did.
    pub(super) fn browse(&mut self) -> bool {
        let entered = !self.scrolling();
        if entered {
            self.mode = Mode::Browse;
        }
        entered
    }

    /// Whether the history is being read, by keys or by the mouse.
    pub(super) fn scrolling(&self) -> bool {
        matches!(self.mode, Mode::Scroll | Mode::Search | Mode::Browse)
    }

    /// Whether the next key is emaki's alone, so that the terminal should send
    /// it in the legacy form. After a repeat or the mouse it may be the pane's.
    pub(super) fn reads_keys(&self) -> bool {
        matches!(
            self.mode,
            Mode::Prefix | Mode::Scroll | Mode::Search | Mode::Rename(_) | Mode::Help
        )
    }

    /// Whether the help is shown.
    pub(super) fn helping(&self) -> bool {
        matches!(self.mode, Mode::Help)
    }

    /// How the next key is read, as the status bar tells it.
    pub(super) fn bar_mode(&self) -> BarMode {
        match self.mode {
            Mode::Normal | Mode::Rename(_) | Mode::Help => BarMode::Normal,
            Mode::Prefix => BarMode::Prefix,
            Mode::Repeat => BarMode::Repeat,
            Mode::Scroll | Mode::Search | Mode::Browse => BarMode::Scroll,
        }
    }

    /// Forgets that the history is being read, for when the pane was returned to
    /// live output by other means.
    pub(super) fn stop_scrolling(&mut self) {
        if self.scrolling() {
            self.mode = Mode::Normal;
        }
    }

    /// Whether a paste or a mouse report is not all here yet.
    pub(super) fn mid_input(&self) -> bool {
        self.pasting.is_some() || !self.held.is_empty()
    }

    /// Forgets the current paste, for when no more of it will come. True if
    /// the pane is owed its end.
    pub(super) fn end_paste(&mut self) -> bool {
        self.held.clear();
        self.pasting.take() == Some(Pasting::Pane)
    }

    /// Stops reading the history, closes a rename and drops the rest of a
    /// paste, for when the pane they were for is no longer focused.
    pub(super) fn focus_lost(&mut self) {
        self.stop_scrolling();
        if self.renaming().is_some() {
            self.mode = Mode::Normal;
        }
        if self.pasting.is_some() {
            self.pasting = Some(Pasting::Nowhere);
        }
    }

    /// The command bound to the key at the start of `input`, and the key's length.
    fn binding(&self, input: &[u8]) -> Option<(Command, usize)> {
        let (key, used) = Key::read(input)?;
        Some((self.bindings.get(key)?, used))
    }

    /// The program opened by the key at the start of `input`, and the key's length.
    fn program(&self, input: &[u8]) -> Option<(Program, usize)> {
        let (key, used) = Key::read(input)?;
        Some((self.bindings.program(key)?.clone(), used))
    }

    fn run(&mut self, actions: &mut Vec<Action>, command: Command) {
        self.mode = match command {
            Command::Scroll(Scroll::Stop | Scroll::Copy) => Mode::Normal,
            Command::Scroll(_) => Mode::Scroll,
            Command::Help => Mode::Help,
            Command::RenamePane => self.open_rename(Rename::Pane),
            Command::RenameWorkspace => self.open_rename(Rename::Workspace),
            _ if command.repeats() => Mode::Repeat,
            _ => Mode::Normal,
        };
        actions.push(Action::Run(command));
    }

    /// The mode of an empty prompt for the name of `target`.
    fn open_rename(&mut self, target: Rename) -> Mode {
        self.query.clear();
        Mode::Rename(target)
    }
}

fn send(actions: &mut Vec<Action>, bytes: &[u8]) {
    match actions.last_mut() {
        Some(Action::Send(sent)) => sent.extend_from_slice(bytes),
        _ => actions.push(Action::Send(bytes.to_vec())),
    }
}

/// Where the prefix first appears in `input`, as its byte or as a kitty key,
/// and the length it has there.
fn find_prefix(input: &[u8], prefix: u8) -> Option<(usize, usize)> {
    (0..input.len()).find_map(|at| {
        if input[at] == prefix {
            return Some((at, 1));
        }
        match kitty::read(&input[at..])? {
            (kitty::Read::Legacy(bytes), used) if bytes == [prefix] => Some((at, used)),
            _ => None,
        }
    })
}

/// Where `marker` first appears in `input`.
fn find(input: &[u8], marker: &[u8]) -> Option<usize> {
    input
        .windows(marker.len())
        .position(|bytes| bytes == marker)
}

/// The step bound in scroll mode to the key at the start of `input`, and the key's length.
fn scroll_binding(input: &[u8]) -> Option<(Scroll, usize)> {
    let scroll = match input {
        [ESC, b'[' | b'O', b'A', ..] => return Some((Scroll::LineUp, 3)),
        [ESC, b'[' | b'O', b'B', ..] => return Some((Scroll::LineDown, 3)),
        [ESC, b'[' | b'O', b'D', ..] => return Some((Scroll::Left, 3)),
        [ESC, b'[' | b'O', b'C', ..] => return Some((Scroll::Right, 3)),
        [ESC, b'[', b'5', b'~', ..] => return Some((Scroll::PageUp, 4)),
        [ESC, b'[', b'6', b'~', ..] => return Some((Scroll::PageDown, 4)),
        // With more after it, `Esc` starts another key.
        [ESC] => Scroll::Stop,
        [b'q', ..] => Scroll::Stop,
        [b'k', ..] => Scroll::LineUp,
        [b'j', ..] => Scroll::LineDown,
        [b'h', ..] => Scroll::Left,
        [b'l', ..] => Scroll::Right,
        [b'w', ..] => Scroll::NextWord,
        [b'b', ..] => Scroll::PrevWord,
        [b'e', ..] => Scroll::WordEnd,
        [b'0', ..] => Scroll::LineStart,
        [b'^', ..] => Scroll::FirstChar,
        [b'$', ..] => Scroll::LineEnd,
        [b'v', ..] => Scroll::Select,
        [b'V', ..] => Scroll::SelectLines,
        [b'y', ..] => Scroll::Copy,
        [b'n', ..] => Scroll::MatchUp,
        [b'N', ..] => Scroll::MatchDown,
        // `Ctrl-u` and `Ctrl-d`.
        [0x15, ..] => Scroll::HalfUp,
        [0x04, ..] => Scroll::HalfDown,
        [b'g', ..] => Scroll::Top,
        [b'G', ..] => Scroll::Bottom,
        _ => return None,
    };
    Some((scroll, 1))
}

/// Bytes taken by the key at the start of a non-empty `input`.
fn key_len(input: &[u8]) -> usize {
    match input {
        // Alt with a key that is itself a sequence.
        [ESC, rest @ ..] if rest.first() == Some(&ESC) => 1 + key_len(rest),
        // The Linux console's F1 to F5.
        [ESC, b'[', b'[', _, ..] => 4,
        // Parameters, then a final byte.
        [ESC, b'[', rest @ ..] => {
            let end = rest.iter().position(|byte| !(0x20..0x40).contains(byte));
            end.map_or(input.len(), |end| end + 3)
        }
        [ESC, b'O', _, ..] => 3,
        [ESC, rest @ ..] if !rest.is_empty() => 1 + key_len(rest),
        // One UTF-8 character.
        [first, rest @ ..] => {
            let more = first.leading_ones().saturating_sub(1) as usize;
            let continued = rest.iter().take(more).take_while(|&&b| b & 0xc0 == 0x80);
            1 + continued.count()
        }
        [] => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::Scroll;
    use Command::*;

    /// The default prefix.
    const PREFIX: u8 = 0x02;

    /// Feeds each read in turn to one parser.
    fn parse(reads: &[&[u8]]) -> Vec<Action> {
        let mut keys = Keys::default();
        reads.iter().flat_map(|read| keys.feed(read)).collect()
    }

    fn sent(bytes: &[u8]) -> Action {
        Action::Send(bytes.to_vec())
    }

    #[test]
    fn input_without_the_prefix_is_sent_unchanged() {
        assert_eq!(parse(&[b"ls -l\r\x1b[A"]), [sent(b"ls -l\r\x1b[A")]);
        assert_eq!(parse(&[b""]), []);
    }

    #[test]
    fn rebinding_keeps_what_was_under_way() {
        let changes = [(Key::Char('n'), Some(Open))];
        let bindings = Bindings::new(Key::Char('\x01'), changes).unwrap();
        let mut keys = Keys::default();
        // Waiting for the key after the prefix, then inside a paste.
        assert_eq!(keys.feed(b"\x02"), []);
        keys.rebind(bindings.clone());
        assert_eq!(keys.feed(b"n"), [Action::Run(Open)]);
        assert_eq!(keys.feed(b"\x01"), []);
        keys.feed(b"\x1b[200~a");
        keys.rebind(Bindings::default());
        assert_eq!(
            keys.feed(b"\x1b[201~n"),
            [Action::Paste(Paste::End), sent(b"n")]
        );
    }

    #[test]
    fn every_binding_runs_its_command() {
        let bindings: [(&[u8], Command); 30] = [
            (b"c", Open),
            (b"v", OpenBelow),
            (b"s", OpenRight),
            (b"k", FocusUp),
            (b"j", FocusDown),
            (b"\x1b[A", FocusUp),
            (b"\x1b[B", FocusDown),
            (b"\x1bOA", FocusUp),
            (b"\x1bOB", FocusDown),
            (b"x", Close),
            (b"h", FocusLeft),
            (b"l", FocusRight),
            (b"\x1b[D", FocusLeft),
            (b"\x1b[C", FocusRight),
            (b"\x1bOD", FocusLeft),
            (b"\x1bOC", FocusRight),
            (b"-", Shrink),
            (b"=", Grow),
            (b"_", ShrinkHeight),
            (b"+", GrowHeight),
            (b"d", Detach),
            (b"r", Reload),
            (b"K", WorkspaceUp),
            (b"J", WorkspaceDown),
            (b"1", Workspace(0)),
            (b"9", Workspace(8)),
            (b"{", MovePaneUp),
            (b"}", MovePaneDown),
            (b"[", Command::Scroll(Scroll::Start)),
            (b"\x1b[5~", Command::Scroll(Scroll::PageUp)),
        ];
        for (key, command) in bindings {
            let input = [b"\x02", key].concat();
            assert_eq!(parse(&[&input]), [Action::Run(command)], "{key:?}");
        }
    }

    #[test]
    fn prefix_lasts_until_the_next_read() {
        assert_eq!(
            parse(&[b"a\x02", b"cb"]),
            [sent(b"a"), Action::Run(Open), sent(b"b")]
        );
    }

    #[test]
    fn prefix_twice_sends_one_and_merges_it() {
        assert_eq!(parse(&[b"a\x02\x02c"]), [sent(b"a\x02c")]);
    }

    #[test]
    fn unbound_keys_are_swallowed_whole() {
        let keys: [&[u8]; 10] = [
            b"y",
            "é".as_bytes(),
            "漢".as_bytes(),
            b"\x1b",
            b"\x1ba",
            b"\x1b[15~",
            b"\x1b[1;5C",
            b"\x1bOP",
            b"\x1b[[A",
            b"\x1b\x1b[C",
        ];
        for key in keys {
            let input = [b"\x02", key].concat();
            assert_eq!(parse(&[&input]), [], "{key:?}");
            assert_eq!(parse(&[&input, b"c"]), [sent(b"c")], "{key:?}");
        }
        assert_eq!(parse(&[b"\x02\x1b[15~ok"]), [sent(b"ok")]);
    }

    #[test]
    fn focus_and_width_keys_repeat() {
        assert_eq!(
            parse(&[b"\x02hl\x1b[C", b"-=\x1bOD"]),
            [
                Action::Run(FocusLeft),
                Action::Run(FocusRight),
                Action::Run(FocusRight),
                Action::Run(Shrink),
                Action::Run(Grow),
                Action::Run(FocusLeft),
            ]
        );
    }

    #[test]
    fn height_keys_repeat() {
        assert_eq!(
            parse(&[b"\x02_+"]),
            [Action::Run(ShrinkHeight), Action::Run(GrowHeight)]
        );
    }

    #[test]
    fn vertical_focus_keys_repeat() {
        assert_eq!(
            parse(&[b"\x02kj\x1b[A", b"\x1bOB"]),
            [
                Action::Run(FocusUp),
                Action::Run(FocusDown),
                Action::Run(FocusUp),
                Action::Run(FocusDown),
            ]
        );
    }

    #[test]
    fn workspace_and_move_keys_repeat() {
        assert_eq!(
            parse(&[b"\x02JK{}"]),
            [
                Action::Run(WorkspaceDown),
                Action::Run(WorkspaceUp),
                Action::Run(MovePaneUp),
                Action::Run(MovePaneDown),
            ]
        );
    }

    #[test]
    fn a_digit_neither_repeats_nor_continues_a_repeat() {
        assert_eq!(parse(&[b"\x0212"]), [Action::Run(Workspace(0)), sent(b"2")]);
        assert_eq!(
            parse(&[b"\x02J2"]),
            [Action::Run(WorkspaceDown), sent(b"2")]
        );
    }

    #[test]
    fn any_other_key_ends_the_repeat_and_reaches_the_pane() {
        for key in [b"c".as_slice(), b"x", b"d", b"z", b"\x1b", b"\x1b[15~"] {
            let input = [b"\x02l", key, b"l"].concat();
            let rest = [key, b"l"].concat();
            assert_eq!(
                parse(&[&input]),
                [Action::Run(FocusRight), sent(&rest)],
                "{key:?}"
            );
        }
    }

    #[test]
    fn prefix_during_a_repeat_starts_again() {
        assert_eq!(
            parse(&[b"\x02l\x02c"]),
            [Action::Run(FocusRight), Action::Run(Open)]
        );
    }

    #[test]
    fn open_close_and_detach_do_not_repeat() {
        let cases = [
            (b'c', Open),
            (b'v', OpenBelow),
            (b's', OpenRight),
            (b'x', Close),
            (b'd', Detach),
        ];
        for (key, command) in cases {
            assert_eq!(
                parse(&[&[PREFIX, key, key]]),
                [Action::Run(command), sent(&[key])]
            );
        }
    }

    fn scrolled(step: Scroll) -> Action {
        Action::Run(Command::Scroll(step))
    }

    #[test]
    fn every_scroll_mode_key_takes_its_step_and_stays() {
        let bindings: [(&[u8], Scroll); 30] = [
            (b"k", Scroll::LineUp),
            (b"j", Scroll::LineDown),
            (b"\x1b[A", Scroll::LineUp),
            (b"\x1b[B", Scroll::LineDown),
            (b"\x1bOA", Scroll::LineUp),
            (b"\x1bOB", Scroll::LineDown),
            (b"h", Scroll::Left),
            (b"l", Scroll::Right),
            (b"\x1b[D", Scroll::Left),
            (b"\x1b[C", Scroll::Right),
            (b"\x1bOD", Scroll::Left),
            (b"\x1bOC", Scroll::Right),
            (b"w", Scroll::NextWord),
            (b"b", Scroll::PrevWord),
            (b"e", Scroll::WordEnd),
            (b"0", Scroll::LineStart),
            (b"^", Scroll::FirstChar),
            (b"$", Scroll::LineEnd),
            (b"v", Scroll::Select),
            (b"V", Scroll::SelectLines),
            (b"n", Scroll::MatchUp),
            (b"N", Scroll::MatchDown),
            (b"\x15", Scroll::HalfUp),
            (b"\x04", Scroll::HalfDown),
            (b"\x1b[5~", Scroll::PageUp),
            (b"\x1b[6~", Scroll::PageDown),
            (b"g", Scroll::Top),
            (b"G", Scroll::Bottom),
            // Reaching the bottom does not leave the mode.
            (b"G", Scroll::Bottom),
            (b"j", Scroll::LineDown),
        ];
        let mut keys = Keys::default();
        assert_eq!(keys.feed(b"\x02["), [scrolled(Scroll::Start)]);
        for (key, step) in bindings {
            assert_eq!(keys.feed(key), [scrolled(step)], "{key:?}");
        }
    }

    #[test]
    fn q_and_a_lone_esc_leave_scroll_mode() {
        for key in [b"q".as_slice(), b"\x1b"] {
            assert_eq!(
                parse(&[b"\x02[", key, b"k"]),
                [scrolled(Scroll::Start), scrolled(Scroll::Stop), sent(b"k")],
                "{key:?}"
            );
        }
        assert_eq!(
            parse(&[b"\x02[qls"]),
            [scrolled(Scroll::Start), scrolled(Scroll::Stop), sent(b"ls")]
        );
    }

    #[test]
    fn y_copies_and_leaves_scroll_mode() {
        assert_eq!(
            parse(&[b"\x02[yls", b"k"]),
            [
                scrolled(Scroll::Start),
                scrolled(Scroll::Copy),
                sent(b"ls"),
                sent(b"k")
            ]
        );
    }

    #[test]
    fn other_keys_are_swallowed_whole_in_scroll_mode() {
        let keys: [&[u8]; 8] = [
            b"z",
            b"x",
            b"\r",
            "漢".as_bytes(),
            b"\x1bq",
            b"\x1b[15~",
            b"\x1b[1;5C",
            b"\x1b\x1b[C",
        ];
        for key in keys {
            assert_eq!(
                parse(&[b"\x02[", key, b"k"]),
                [scrolled(Scroll::Start), scrolled(Scroll::LineUp)],
                "{key:?}"
            );
        }
    }

    /// A parser with the search prompt open.
    fn searching() -> Keys {
        let mut keys = Keys::default();
        keys.feed(b"\x02[/");
        keys
    }

    fn search(text: &str) -> Action {
        Action::Search(text.to_string())
    }

    #[test]
    fn the_prompt_takes_text_until_enter() {
        let mut keys = searching();
        assert_eq!(keys.prompt(), Some(""));
        // Keys bound in scroll mode are text here.
        assert_eq!(keys.feed("qn/ é漢".as_bytes()), []);
        assert_eq!(keys.prompt(), Some("qn/ é漢"));
        assert_eq!(
            keys.feed(b"\rk"),
            [search("qn/ é漢"), scrolled(Scroll::LineUp)]
        );
        assert_eq!(keys.prompt(), None);
        keys.feed(b"/");
        assert_eq!(keys.prompt(), Some(""));
    }

    #[test]
    fn the_prompt_is_edited_and_swallows_other_keys() {
        let mut keys = searching();
        keys.feed("aé".as_bytes());
        for backspace in [b"\x7f", b"\x08"] {
            keys.feed(b"z");
            keys.feed(backspace);
        }
        assert_eq!(keys.prompt(), Some("aé"));
        let others: [&[u8]; 6] = [b"\t", b"\x1b[A", b"\x1b[15~", b"\x1ba", b"\x04", b"\xff"];
        for key in others {
            assert_eq!(keys.feed(key), [], "{key:?}");
            assert_eq!(keys.prompt(), Some("aé"), "{key:?}");
        }
        keys.feed(b"\x15b");
        assert_eq!(keys.prompt(), Some("b"));
    }

    #[test]
    fn the_prompt_closes_without_a_search() {
        for key in [b"\x1b".as_slice(), b"\r", b"\x7f"] {
            let mut keys = searching();
            assert_eq!(keys.feed(key), [], "{key:?}");
            assert_eq!(keys.prompt(), None, "{key:?}");
            assert_eq!(keys.feed(b"k"), [scrolled(Scroll::LineUp)], "{key:?}");
        }
    }

    #[test]
    fn prefix_and_lost_focus_leave_the_prompt() {
        let mut keys = searching();
        assert_eq!(
            keys.feed(b"a\x02c"),
            [scrolled(Scroll::Stop), Action::Run(Open)]
        );
        assert_eq!(keys.prompt(), None);

        let mut keys = searching();
        keys.focus_lost();
        assert_eq!(keys.feed(b"k"), [sent(b"k")]);
    }

    #[test]
    fn a_paste_at_the_prompt_is_dropped() {
        let mut keys = searching();
        assert_eq!(keys.feed(b"\x1b[200~ab\r\x1b[201~"), []);
        assert_eq!(keys.prompt(), Some(""));
    }

    /// A parser with the prompt for a pane's name open.
    fn naming() -> Keys {
        let mut keys = Keys::default();
        keys.feed(b"\x02,");
        keys
    }

    fn renamed(target: Rename, text: &str) -> Action {
        Action::Rename(target, text.to_string())
    }

    #[test]
    fn a_name_is_read_in_one_read_with_its_command() {
        assert_eq!(
            parse(&[b"\x02,ab\rls"]),
            [
                Action::Run(RenamePane),
                renamed(Rename::Pane, "ab"),
                sent(b"ls")
            ]
        );
        assert_eq!(
            parse(&[b"\x02.q\r"]),
            [
                Action::Run(RenameWorkspace),
                renamed(Rename::Workspace, "q")
            ]
        );
    }

    #[test]
    fn a_name_takes_utf8_and_starts_empty() {
        let mut keys = naming();
        assert_eq!(keys.renaming(), Some(Rename::Pane));
        assert!(keys.reads_keys() && !keys.scrolling());
        assert_eq!(keys.feed("é".as_bytes()), []);
        assert_eq!(keys.feed("漢".as_bytes()), []);
        assert_eq!(keys.prompt(), Some("é漢"));
        assert_eq!(keys.feed(b"\r"), [renamed(Rename::Pane, "é漢")]);
        assert_eq!((keys.prompt(), keys.renaming()), (None, None));
        keys.feed(b"\x02,");
        assert_eq!(keys.prompt(), Some(""));
    }

    #[test]
    fn an_empty_name_is_given_only_by_enter() {
        let mut keys = naming();
        assert_eq!(keys.feed(b"\r"), [renamed(Rename::Pane, "")]);
        for key in [b"\x1b".as_slice(), b"\x7f"] {
            let mut keys = naming();
            assert_eq!(keys.feed(key), [], "{key:?}");
            assert_eq!(keys.prompt(), None, "{key:?}");
            assert_eq!(keys.feed(b"k"), [sent(b"k")], "{key:?}");
        }
    }

    #[test]
    fn the_prefix_leaves_a_rename_for_its_command() {
        let mut keys = naming();
        assert_eq!(keys.feed(b"a\x02c"), [Action::Run(Open)]);
        assert_eq!(keys.prompt(), None);
    }

    #[test]
    fn a_press_or_the_wheel_closes_a_rename() {
        for report in [b"\x1b[<0;1;1M".as_slice(), b"\x1b[<64;1;1M"] {
            let mut keys = naming();
            assert_eq!(keys.feed(report), [], "{report:?}");
            assert_eq!(keys.prompt(), None, "{report:?}");
        }
    }

    #[test]
    fn a_paste_at_a_rename_is_dropped_and_lost_focus_closes_it() {
        let mut keys = naming();
        assert_eq!(keys.feed(b"\x1b[200~ab\r\x1b[201~"), []);
        assert_eq!(keys.prompt(), Some(""));
        keys.focus_lost();
        assert_eq!(keys.feed(b"k"), [sent(b"k")]);
    }

    #[test]
    fn enter_and_esc_work_at_a_rename_as_kitty_keys() {
        let mut keys = naming();
        keys.feed(b"\x1b[97u");
        assert_eq!(keys.feed(b"\x1b[13u"), [renamed(Rename::Pane, "a")]);
        keys.feed(b"\x02,");
        assert_eq!(keys.feed(b"\x1b[27u"), []);
        assert_eq!(keys.prompt(), None);
    }

    #[test]
    fn prefix_leaves_scroll_mode_before_its_command_is_read() {
        assert_eq!(
            parse(&[b"\x02[\x02", b"lz"]),
            [
                scrolled(Scroll::Start),
                scrolled(Scroll::Stop),
                Action::Run(FocusRight),
                sent(b"z"),
            ]
        );
    }

    #[test]
    fn page_up_after_the_prefix_enters_scroll_mode() {
        assert_eq!(
            parse(&[b"\x02\x1b[5~k"]),
            [scrolled(Scroll::PageUp), scrolled(Scroll::LineUp)]
        );
    }

    #[test]
    fn scroll_keys_do_not_continue_a_repeat() {
        assert_eq!(parse(&[b"\x02l["]), [Action::Run(FocusRight), sent(b"[")]);
    }

    #[test]
    fn losing_focus_leaves_only_scroll_mode() {
        let mut keys = Keys::default();
        keys.feed(b"\x02[");
        keys.focus_lost();
        assert_eq!(keys.feed(b"k"), [sent(b"k")]);

        keys.feed(b"\x02");
        keys.focus_lost();
        assert_eq!(keys.feed(b"c"), [Action::Run(Open)]);
    }

    #[test]
    fn the_prefix_is_read_as_a_kitty_key() {
        assert_eq!(
            parse(&[b"ls\x1b[98;5ud"]),
            [sent(b"ls"), Action::Run(Detach)]
        );
        let mut keys = Keys::default();
        assert_eq!(keys.feed(b"\x1b[98;5u"), []);
        // Letting go of it, or of `Ctrl`, is not the next key.
        assert_eq!(keys.feed(b"\x1b[98;5:3u\x1b[57442;1:3u"), []);
        assert_eq!(keys.feed(b"d"), [Action::Run(Detach)]);
    }

    #[test]
    fn a_kitty_esc_leaves_scroll_mode_and_search() {
        let mut keys = searching();
        assert_eq!(keys.feed(b"\x1b[27u"), []);
        assert_eq!(keys.prompt(), None);
        assert_eq!(keys.feed(b"\x1b[27u"), [scrolled(Scroll::Stop)]);
    }

    #[test]
    fn enter_and_backspace_work_at_the_prompt_as_kitty_keys() {
        let mut keys = searching();
        keys.feed(b"\x1b[97u\x1b[98u\x1b[127u");
        assert_eq!(keys.prompt(), Some("a"));
        assert_eq!(keys.feed(b"\x1b[13u"), [search("a")]);
        assert_eq!(keys.prompt(), None);
    }

    #[test]
    fn a_kitty_key_after_a_repeat_reaches_the_pane_unchanged() {
        assert_eq!(
            parse(&[b"\x02l", b"\x1b[13;2u"]),
            [Action::Run(FocusRight), sent(b"\x1b[13;2u")]
        );
    }

    #[test]
    fn a_kitty_key_after_browsing_reaches_the_pane_unchanged() {
        let mut keys = Keys::default();
        keys.browse();
        // A release leaves the history where it is.
        assert_eq!(keys.feed(b"\x1b[97;1:3u"), []);
        assert_eq!(
            keys.feed(b"\x1b[97u"),
            [scrolled(Scroll::Stop), sent(b"\x1b[97u")]
        );
    }

    #[test]
    fn kitty_keys_are_sent_unchanged_without_the_prefix() {
        let input = b"\x1b[13;2u\x1b[97;1:3u\x1b[27u";
        assert_eq!(parse(&[input]), [sent(input)]);
    }

    /// A parser with `Ctrl-a` as the prefix and `changes` to the default keys.
    fn configured(changes: &[(char, Option<Command>)]) -> Keys {
        let changes = changes.iter().map(|&(key, to)| (Key::Char(key), to));
        Keys::new(Bindings::new(Key::Char('\x01'), changes).unwrap())
    }

    #[test]
    fn a_changed_prefix_replaces_the_old_one() {
        let mut keys = configured(&[]);
        assert_eq!(keys.feed(b"\x02c"), [sent(b"\x02c")]);
        assert_eq!(keys.feed(b"a\x01c"), [sent(b"a"), Action::Run(Open)]);
        assert_eq!(keys.feed(b"\x01\x01"), [sent(b"\x01")]);
        assert_eq!(
            keys.feed(b"\x01[\x01c"),
            [
                scrolled(Scroll::Start),
                scrolled(Scroll::Stop),
                Action::Run(Open)
            ]
        );
    }

    #[test]
    fn a_rebound_key_runs_its_new_command() {
        let mut keys = configured(&[('é', Some(FocusLeft))]);
        assert_eq!(
            keys.feed("\x01éé".as_bytes()),
            [Action::Run(FocusLeft), Action::Run(FocusLeft)]
        );
    }

    #[test]
    fn an_unbound_key_is_swallowed_and_ends_a_repeat() {
        let mut keys = configured(&[('c', None)]);
        assert_eq!(keys.feed(b"\x01c"), []);
        assert_eq!(keys.feed(b"\x01lc"), [Action::Run(FocusRight), sent(b"c")]);
    }

    #[test]
    fn a_program_key_opens_only_after_the_prefix() {
        let program = Program {
            open: OpenRight,
            argv: vec!["lazygit".into()],
            keep: false,
        };
        let bindings = Bindings::default()
            .with_programs([(Key::Char('g'), program.clone())])
            .unwrap();
        let mut keys = Keys::new(bindings);
        let launch = Action::Launch(program);
        assert_eq!(keys.feed(b"\x02gg"), [launch.clone(), sent(b"g")]);
        // Not while another command repeats.
        assert_eq!(keys.feed(b"\x02lg"), [Action::Run(FocusRight), sent(b"g")]);
        // As a kitty key.
        assert_eq!(keys.feed(b"\x02"), []);
        assert_eq!(keys.feed(b"\x1b[103u"), [launch]);
    }

    #[test]
    fn split_arrow_is_not_recognised() {
        assert_eq!(parse(&[b"\x02\x1b", b"[C"]), [sent(b"[C")]);
    }

    fn pasted(part: Paste) -> Action {
        Action::Paste(part)
    }

    fn text(bytes: &[u8]) -> Action {
        pasted(Paste::Text(bytes.to_vec()))
    }

    #[test]
    fn nothing_in_a_paste_is_a_key() {
        assert_eq!(
            parse(&[b"a\x1b[200~\x02dq\x1b\x1b[200~\x1b[201~\x02c"]),
            [
                sent(b"a"),
                pasted(Paste::Start),
                text(b"\x02dq\x1b\x1b[200~"),
                pasted(Paste::End),
                Action::Run(Open),
            ]
        );
    }

    #[test]
    fn a_paste_lasts_across_reads() {
        assert_eq!(
            parse(&[b"\x1b[200~", b"\x02", b"q", b"\x1b", b"\x1b[201~k"]),
            [
                pasted(Paste::Start),
                text(b"\x02"),
                text(b"q"),
                text(b"\x1b"),
                pasted(Paste::End),
                sent(b"k"),
            ]
        );
    }

    #[test]
    fn a_split_end_marker_is_reassembled() {
        let input = b"ab\x1b[201~c";
        for at in 3..2 + PASTE_END.len() {
            let mut keys = Keys::default();
            keys.feed(PASTE_START);
            assert_eq!(keys.feed(&input[..at]), [text(b"ab")], "{at}");
            assert_eq!(
                keys.feed(&input[at..]),
                [pasted(Paste::End), sent(b"c")],
                "{at}"
            );
        }
    }

    #[test]
    fn a_partial_end_marker_that_goes_on_otherwise_is_text() {
        assert_eq!(
            parse(&[b"\x1b[200~\x1b[20", b"2~"]),
            [pasted(Paste::Start), text(b"\x1b[202~")]
        );
    }

    #[test]
    fn a_paste_ends_the_prefix_and_a_repeat() {
        let paste = b"\x1b[200~x\x1b[201~l";
        let whole = [pasted(Paste::Start), text(b"x"), pasted(Paste::End)];
        for keys in [b"\x02".as_slice(), b"\x02l"] {
            let actions = parse(&[keys, paste]);
            let rest = &actions[actions.len() - 4..];
            assert_eq!(rest[..3], whole, "{keys:?}");
            assert_eq!(rest[3], sent(b"l"), "{keys:?}");
        }
    }

    #[test]
    fn a_paste_in_scroll_mode_is_swallowed() {
        assert_eq!(
            parse(&[b"\x02[\x1b[200~q\x02c", b"\x1b[201~k"]),
            [scrolled(Scroll::Start), scrolled(Scroll::LineUp)]
        );
    }

    #[test]
    fn a_paste_can_be_ended_early() {
        let mut keys = Keys::default();
        assert!(!keys.end_paste());

        keys.feed(b"\x1b[200~a\x1b[20");
        assert!(keys.end_paste());
        assert_eq!(keys.feed(b"1~"), [sent(b"1~")]);

        // A swallowed paste owes the pane nothing.
        keys.feed(b"\x02[\x1b[200~");
        assert!(!keys.end_paste());
        assert_eq!(keys.feed(b"k"), [scrolled(Scroll::LineUp)]);
    }

    #[test]
    fn losing_focus_drops_the_rest_of_a_paste() {
        let mut keys = Keys::default();
        keys.feed(b"\x1b[200~a");
        keys.focus_lost();
        assert_eq!(keys.feed(b"\x02c\x1b[201~k"), [sent(b"k")]);
    }

    fn moused(report: &[u8]) -> Action {
        match mouse::read(report) {
            Read::Report(mouse, _) => Action::Mouse(mouse),
            other => panic!("{other:?}"),
        }
    }

    const CLICK: &[u8] = b"\x1b[<0;3;4M";

    #[test]
    fn a_mouse_report_is_neither_sent_nor_a_key() {
        let input = [b"a".as_slice(), CLICK, b"b"].concat();
        assert_eq!(parse(&[&input]), [sent(b"a"), moused(CLICK), sent(b"b")]);
    }

    #[test]
    fn a_split_mouse_report_is_reassembled() {
        for at in MOUSE_START.len()..CLICK.len() {
            assert_eq!(
                parse(&[&CLICK[..at], &CLICK[at..]]),
                [moused(CLICK)],
                "{at}"
            );
        }
    }

    #[test]
    fn a_broken_mouse_report_is_dropped() {
        assert_eq!(parse(&[b"\x1b[<0;1Mls"]), [sent(b"ls")]);
    }

    #[test]
    fn a_mouse_report_ends_the_prefix_and_a_repeat() {
        for keys in [b"\x02".as_slice(), b"\x02l"] {
            let actions = parse(&[keys, CLICK, b"l"]);
            let rest = &actions[actions.len() - 2..];
            assert_eq!(rest, [moused(CLICK), sent(b"l")], "{keys:?}");
        }
    }

    #[test]
    fn a_mouse_report_in_a_paste_is_text() {
        let input = [PASTE_START, CLICK, PASTE_END, CLICK].concat();
        assert_eq!(
            parse(&[&input]),
            [
                pasted(Paste::Start),
                text(CLICK),
                pasted(Paste::End),
                moused(CLICK),
            ]
        );
    }

    #[test]
    fn a_mouse_report_keeps_scroll_mode() {
        assert_eq!(
            parse(&[b"\x02[", CLICK, b"k"]),
            [
                scrolled(Scroll::Start),
                moused(CLICK),
                scrolled(Scroll::LineUp)
            ]
        );
    }

    #[test]
    fn a_key_leaves_browse_mode_and_is_then_read() {
        for (key, then) in [(b"q".as_slice(), sent(b"q")), (b"\x02c", Action::Run(Open))] {
            let mut keys = Keys::default();
            assert!(keys.browse());
            assert_eq!(keys.feed(key), [scrolled(Scroll::Stop), then], "{key:?}");
            assert!(!keys.scrolling());
        }
    }

    #[test]
    fn a_paste_leaves_browse_mode_and_reaches_the_pane() {
        let mut keys = Keys::default();
        keys.browse();
        assert_eq!(
            keys.feed(b"\x1b[200~x\x1b[201~"),
            [
                scrolled(Scroll::Stop),
                pasted(Paste::Start),
                text(b"x"),
                pasted(Paste::End),
            ]
        );
    }

    #[test]
    fn a_mouse_report_keeps_browse_mode() {
        let mut keys = Keys::default();
        keys.browse();
        assert_eq!(keys.feed(CLICK), [moused(CLICK)]);
        assert!(keys.scrolling());
    }

    /// A parser that has just opened the help.
    fn helped() -> Keys {
        let mut keys = Keys::default();
        assert_eq!(keys.feed(b"\x02?"), [Action::Run(Help)]);
        assert!(keys.helping());
        keys
    }

    #[test]
    fn any_key_closes_the_help_and_is_swallowed_whole() {
        let pressed: [&[u8]; 6] = [b"q", b"\x02", b"\x1b", b"\x1b[15~", "漢".as_bytes(), b"?"];
        for key in pressed {
            let mut keys = helped();
            assert_eq!(keys.feed(key), [], "{key:?}");
            assert!(!keys.helping(), "{key:?}");
            assert_eq!(keys.feed(b"c"), [sent(b"c")], "{key:?}");
        }
        assert_eq!(parse(&[b"\x02?\x1b[Als"]), [Action::Run(Help), sent(b"ls")]);
    }

    #[test]
    fn a_press_closes_the_help_and_is_swallowed() {
        for press in [CLICK, b"\x1b[<64;3;4M"] {
            let mut keys = helped();
            assert_eq!(keys.feed(press), [], "{press:?}");
            assert!(!keys.helping(), "{press:?}");
        }

        let release = b"\x1b[<0;3;4m";
        let mut keys = helped();
        assert_eq!(keys.feed(release), [moused(release)]);
        assert!(keys.helping());
    }

    #[test]
    fn a_paste_closes_the_help_and_reaches_the_pane() {
        let mut keys = helped();
        assert_eq!(
            keys.feed(b"\x1b[200~x\x1b[201~"),
            [pasted(Paste::Start), text(b"x"), pasted(Paste::End)]
        );
        assert!(!keys.helping());
    }

    #[test]
    fn the_bar_is_told_how_the_next_key_is_read() {
        let steps: [(&[u8], BarMode); 7] = [
            (b"a", BarMode::Normal),
            (b"\x02", BarMode::Prefix),
            (b"l", BarMode::Repeat),
            (b"z", BarMode::Normal),
            (b"\x02[", BarMode::Scroll),
            (b"q", BarMode::Normal),
            (b"\x02?", BarMode::Normal),
        ];
        let mut keys = Keys::default();
        for (input, mode) in steps {
            keys.feed(input);
            assert_eq!(keys.bar_mode(), mode, "{input:?}");
        }

        let mut keys = Keys::default();
        keys.browse();
        assert_eq!(keys.bar_mode(), BarMode::Scroll);
    }

    #[test]
    fn browsing_starts_only_when_the_history_is_not_being_read() {
        let mut keys = Keys::default();
        assert!(keys.browse());
        assert!(!keys.browse());
        keys.stop_scrolling();
        assert_eq!(keys.feed(b"q"), [sent(b"q")]);

        keys.feed(b"\x02[");
        assert!(!keys.browse());
        assert_eq!(keys.feed(b"k"), [scrolled(Scroll::LineUp)]);

        keys.stop_scrolling();
        keys.browse();
        keys.focus_lost();
        assert!(!keys.scrolling());
    }
}

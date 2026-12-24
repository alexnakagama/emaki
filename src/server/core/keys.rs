//! Splits client input into bytes for the pane and commands after the prefix.
//!
//! A key split across reads is not reassembled, so that `Esc` needs no timer.

use crate::term::Scroll;

/// `Ctrl-b`.
const PREFIX: u8 = 0x02;
const ESC: u8 = 0x1b;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    Open,
    OpenBelow,
    Close,
    FocusLeft,
    FocusRight,
    FocusUp,
    FocusDown,
    WorkspaceUp,
    WorkspaceDown,
    /// The workspace at this position, counting from 0 at the top.
    Workspace(usize),
    MoveColumnUp,
    MoveColumnDown,
    CycleWidth,
    Shrink,
    Grow,
    Detach,
    /// A step through the focused pane's history.
    Scroll(Scroll),
}

impl Command {
    /// Whether the command's key works again without the prefix.
    fn repeats(self) -> bool {
        !matches!(
            self,
            Command::Open
                | Command::OpenBelow
                | Command::Close
                | Command::Workspace(_)
                | Command::Detach
                | Command::Scroll(_)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Action {
    Send(Vec<u8>),
    Run(Command),
}

#[derive(Debug, Clone, Copy, Default)]
enum Mode {
    #[default]
    Normal,
    Prefix,
    Repeat,
    /// Keys move through the history; none reaches the pane.
    Scroll,
}

/// The prefix state, which lasts from one read to the next.
#[derive(Debug, Clone, Default)]
pub(super) struct Keys {
    mode: Mode,
}

impl Keys {
    /// What `input` asks for, in order. Adjacent bytes to send are merged.
    pub(super) fn feed(&mut self, mut input: &[u8]) -> Vec<Action> {
        let mut actions = Vec::new();
        while let Some(&first) = input.first() {
            let used = match self.mode {
                Mode::Normal if first == PREFIX => {
                    self.mode = Mode::Prefix;
                    1
                }
                Mode::Normal => {
                    let end = input.iter().position(|&byte| byte == PREFIX);
                    let end = end.unwrap_or(input.len());
                    send(&mut actions, &input[..end]);
                    end
                }
                Mode::Prefix if first == PREFIX => {
                    self.mode = Mode::Normal;
                    send(&mut actions, &[PREFIX]);
                    1
                }
                Mode::Prefix => match binding(input) {
                    Some((command, used)) => {
                        self.run(&mut actions, command);
                        used
                    }
                    None => {
                        self.mode = Mode::Normal;
                        key_len(input)
                    }
                },
                Mode::Repeat => match binding(input) {
                    Some((command, used)) if command.repeats() => {
                        self.run(&mut actions, command);
                        used
                    }
                    // Read again as ordinary input.
                    _ => {
                        self.mode = Mode::Normal;
                        0
                    }
                },
                Mode::Scroll if first == PREFIX => {
                    actions.push(Action::Run(Command::Scroll(Scroll::Stop)));
                    self.mode = Mode::Prefix;
                    1
                }
                Mode::Scroll => match scroll_binding(input) {
                    Some((scroll, used)) => {
                        self.run(&mut actions, Command::Scroll(scroll));
                        used
                    }
                    None => key_len(input),
                },
            };
            input = &input[used..];
        }
        actions
    }

    /// Leaves scroll mode, for when the pane being read is no longer focused.
    pub(super) fn stop_scrolling(&mut self) {
        if matches!(self.mode, Mode::Scroll) {
            self.mode = Mode::Normal;
        }
    }

    fn run(&mut self, actions: &mut Vec<Action>, command: Command) {
        self.mode = match command {
            Command::Scroll(Scroll::Stop) => Mode::Normal,
            Command::Scroll(_) => Mode::Scroll,
            _ if command.repeats() => Mode::Repeat,
            _ => Mode::Normal,
        };
        actions.push(Action::Run(command));
    }
}

fn send(actions: &mut Vec<Action>, bytes: &[u8]) {
    match actions.last_mut() {
        Some(Action::Send(sent)) => sent.extend_from_slice(bytes),
        _ => actions.push(Action::Send(bytes.to_vec())),
    }
}

/// The command bound to the key at the start of `input`, and the key's length.
fn binding(input: &[u8]) -> Option<(Command, usize)> {
    let command = match input {
        [ESC, b'[' | b'O', b'A', ..] => return Some((Command::FocusUp, 3)),
        [ESC, b'[' | b'O', b'B', ..] => return Some((Command::FocusDown, 3)),
        [ESC, b'[' | b'O', b'C', ..] => return Some((Command::FocusRight, 3)),
        [ESC, b'[' | b'O', b'D', ..] => return Some((Command::FocusLeft, 3)),
        [ESC, b'[', b'5', b'~', ..] => return Some((Command::Scroll(Scroll::PageUp), 4)),
        [b'[', ..] => Command::Scroll(Scroll::Start),
        [b'c', ..] => Command::Open,
        [b'v', ..] => Command::OpenBelow,
        [b'x', ..] => Command::Close,
        [b'h', ..] => Command::FocusLeft,
        [b'l', ..] => Command::FocusRight,
        [b'k', ..] => Command::FocusUp,
        [b'j', ..] => Command::FocusDown,
        [b'K', ..] => Command::WorkspaceUp,
        [b'J', ..] => Command::WorkspaceDown,
        [digit @ b'1'..=b'9', ..] => Command::Workspace(usize::from(digit - b'1')),
        [b'{', ..] => Command::MoveColumnUp,
        [b'}', ..] => Command::MoveColumnDown,
        [b'r', ..] => Command::CycleWidth,
        [b'-', ..] => Command::Shrink,
        [b'=', ..] => Command::Grow,
        [b'd', ..] => Command::Detach,
        _ => return None,
    };
    Some((command, 1))
}

/// The step bound in scroll mode to the key at the start of `input`, and the key's length.
fn scroll_binding(input: &[u8]) -> Option<(Scroll, usize)> {
    let scroll = match input {
        [ESC, b'[' | b'O', b'A', ..] => return Some((Scroll::LineUp, 3)),
        [ESC, b'[' | b'O', b'B', ..] => return Some((Scroll::LineDown, 3)),
        [ESC, b'[', b'5', b'~', ..] => return Some((Scroll::PageUp, 4)),
        [ESC, b'[', b'6', b'~', ..] => return Some((Scroll::PageDown, 4)),
        // With more after it, `Esc` starts another key.
        [ESC] => Scroll::Stop,
        [b'q', ..] => Scroll::Stop,
        [b'k', ..] => Scroll::LineUp,
        [b'j', ..] => Scroll::LineDown,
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
    fn every_binding_runs_its_command() {
        let bindings: [(&[u8], Command); 27] = [
            (b"c", Open),
            (b"v", OpenBelow),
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
            (b"r", CycleWidth),
            (b"-", Shrink),
            (b"=", Grow),
            (b"d", Detach),
            (b"K", WorkspaceUp),
            (b"J", WorkspaceDown),
            (b"1", Workspace(0)),
            (b"9", Workspace(8)),
            (b"{", MoveColumnUp),
            (b"}", MoveColumnDown),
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
            b"z",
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
            parse(&[b"\x02hl\x1b[C", b"r-=\x1bOD"]),
            [
                Action::Run(FocusLeft),
                Action::Run(FocusRight),
                Action::Run(FocusRight),
                Action::Run(CycleWidth),
                Action::Run(Shrink),
                Action::Run(Grow),
                Action::Run(FocusLeft),
            ]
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
                Action::Run(MoveColumnUp),
                Action::Run(MoveColumnDown),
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
        let bindings: [(&[u8], Scroll); 14] = [
            (b"k", Scroll::LineUp),
            (b"j", Scroll::LineDown),
            (b"\x1b[A", Scroll::LineUp),
            (b"\x1b[B", Scroll::LineDown),
            (b"\x1bOA", Scroll::LineUp),
            (b"\x1bOB", Scroll::LineDown),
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
    fn stop_scrolling_leaves_only_scroll_mode() {
        let mut keys = Keys::default();
        keys.feed(b"\x02[");
        keys.stop_scrolling();
        assert_eq!(keys.feed(b"k"), [sent(b"k")]);

        keys.feed(b"\x02");
        keys.stop_scrolling();
        assert_eq!(keys.feed(b"c"), [Action::Run(Open)]);
    }

    #[test]
    fn split_arrow_is_not_recognised() {
        assert_eq!(parse(&[b"\x02\x1b", b"[C"]), [sent(b"[C")]);
    }
}

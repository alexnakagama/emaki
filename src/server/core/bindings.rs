//! The keys that work after the prefix, and what they are called.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::term::Scroll;

const ESC: u8 = 0x1b;

/// The most characters of a program and its arguments that the help lists.
const PROGRAM_WIDTH: usize = 40;

const PREFIX_BOUND: &str = "the prefix cannot also be bound to a command";

/// Commands that are named without a number.
const NAMES: [(&str, Command); 30] = [
    ("open", Command::Open),
    ("open-right", Command::OpenRight),
    ("open-below", Command::OpenBelow),
    ("close", Command::Close),
    ("rerun", Command::Rerun),
    ("zoom", Command::Zoom),
    ("focus-left", Command::FocusLeft),
    ("focus-right", Command::FocusRight),
    ("focus-up", Command::FocusUp),
    ("focus-down", Command::FocusDown),
    ("last-pane", Command::LastPane),
    ("swap-previous", Command::SwapPrevious),
    ("swap-next", Command::SwapNext),
    ("equalize", Command::Equalize),
    ("workspace-up", Command::WorkspaceUp),
    ("workspace-down", Command::WorkspaceDown),
    ("last-workspace", Command::LastWorkspace),
    ("move-pane-up", Command::MovePaneUp),
    ("move-pane-down", Command::MovePaneDown),
    ("shrink", Command::Shrink),
    ("grow", Command::Grow),
    ("shrink-height", Command::ShrinkHeight),
    ("grow-height", Command::GrowHeight),
    ("detach", Command::Detach),
    ("reload", Command::Reload),
    ("scroll", Command::Scroll(Scroll::Start)),
    ("scroll-page-up", Command::Scroll(Scroll::PageUp)),
    ("help", Command::Help),
    ("rename-pane", Command::RenamePane),
    ("rename-workspace", Command::RenameWorkspace),
];

/// A heading of the help and the lines under it, each naming its commands.
struct Group {
    name: &'static str,
    what: &'static str,
    lines: &'static [(&'static [Command], &'static str)],
}

/// The help, in the order it is listed. `Workspace(0)` stands for every
/// position.
const HELP: [Group; 3] = [
    Group {
        name: "Panes",
        what: "splitting the screen",
        lines: &[
            (
                &[Command::Open, Command::OpenRight, Command::OpenBelow],
                "open / right / below",
            ),
            (&[Command::Close, Command::Rerun], "close / run again"),
            (&[Command::Zoom], "zoom"),
            (
                &[Command::FocusLeft, Command::FocusRight],
                "focus left / right",
            ),
            (
                &[Command::FocusUp, Command::FocusDown, Command::LastPane],
                "focus up / down / last",
            ),
            (&[Command::Shrink, Command::Grow], "narrower / wider"),
            (
                &[Command::ShrinkHeight, Command::GrowHeight],
                "shorter / taller",
            ),
            (
                &[Command::SwapPrevious, Command::SwapNext],
                "swap with the previous / next",
            ),
            (&[Command::Equalize], "even out sizes"),
            (
                &[Command::MovePaneUp, Command::MovePaneDown],
                "move to the workspace above / below",
            ),
            (&[Command::RenamePane], "rename"),
        ],
    },
    Group {
        name: "Workspaces",
        what: "screens above and below",
        lines: &[
            (
                &[
                    Command::WorkspaceUp,
                    Command::WorkspaceDown,
                    Command::LastWorkspace,
                ],
                "above / below / last",
            ),
            (&[Command::Workspace(0)], "go to"),
            (&[Command::RenameWorkspace], "rename"),
        ],
    },
    Group {
        name: "Session",
        what: "keeps running when detached",
        lines: &[
            (
                &[
                    Command::Scroll(Scroll::Start),
                    Command::Scroll(Scroll::PageUp),
                ],
                "scroll mode / up a page",
            ),
            (
                &[Command::Detach, Command::Reload],
                "detach / reload settings",
            ),
            (&[Command::Help], "help"),
        ],
    },
];

/// The hints shown after the prefix: the commands whose keys each one names.
const HINTS: [(&[Command], &str); 9] = [
    (&[Command::Open], "new"),
    (&[Command::OpenRight, Command::OpenBelow], "split"),
    (&[Command::Close], "close"),
    (
        &[
            Command::FocusLeft,
            Command::FocusDown,
            Command::FocusUp,
            Command::FocusRight,
        ],
        "focus",
    ),
    (&[Command::Zoom], "zoom"),
    (&[Command::Scroll(Scroll::Start)], "scroll"),
    (&[Command::WorkspaceUp, Command::WorkspaceDown], "workspace"),
    (&[Command::Detach], "detach"),
    (&[Command::Help], "all keys"),
];

/// A key that can be bound. A control key is its control character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Char(char),
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
}

impl Key {
    /// The key at the start of `input`, and its length. `None` for an empty
    /// input, any other sequence starting with `Esc`, and invalid UTF-8.
    pub fn read(input: &[u8]) -> Option<(Key, usize)> {
        match input {
            [ESC, b'[' | b'O', b'A', ..] => Some((Key::Up, 3)),
            [ESC, b'[' | b'O', b'B', ..] => Some((Key::Down, 3)),
            [ESC, b'[' | b'O', b'C', ..] => Some((Key::Right, 3)),
            [ESC, b'[' | b'O', b'D', ..] => Some((Key::Left, 3)),
            [ESC, b'[', b'5', b'~', ..] => Some((Key::PageUp, 4)),
            [ESC, b'[', b'6', b'~', ..] => Some((Key::PageDown, 4)),
            [] | [ESC, ..] => None,
            _ => {
                let start = &input[..input.len().min(4)];
                let chunk = start.utf8_chunks().next()?;
                let key = chunk.valid().chars().next()?;
                Some((Key::Char(key), key.len_utf8()))
            }
        }
    }
}

impl FromStr for Key {
    type Err = String;

    /// Every key has one spelling.
    fn from_str(text: &str) -> Result<Self, String> {
        let unknown = || format!("unknown key `{text}`");
        let key = match text {
            "space" => Key::Char(' '),
            "enter" => Key::Char('\r'),
            "tab" => Key::Char('\t'),
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "page-up" => Key::PageUp,
            "page-down" => Key::PageDown,
            "ctrl-space" => Key::Char('\0'),
            "ctrl-i" => return Err("write `tab` instead of `ctrl-i`".into()),
            "ctrl-m" => return Err("write `enter` instead of `ctrl-m`".into()),
            _ => {
                if let Some(letter) = text.strip_prefix("ctrl-") {
                    match letter.as_bytes() {
                        &[letter @ b'a'..=b'z'] => Key::Char(char::from(letter - b'a' + 1)),
                        _ => return Err(unknown()),
                    }
                } else {
                    let mut chars = text.chars();
                    match (chars.next(), chars.next()) {
                        (Some(key), None) if !key.is_control() && !key.is_whitespace() => {
                            Key::Char(key)
                        }
                        _ => return Err(unknown()),
                    }
                }
            }
        };
        Ok(key)
    }
}

impl fmt::Display for Key {
    /// The spelling `FromStr` reads.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match *self {
            Key::Char(' ') => "space",
            Key::Char('\r') => "enter",
            Key::Char('\t') => "tab",
            Key::Char('\0') => "ctrl-space",
            Key::Char(key @ '\x01'..='\x1a') => {
                let letter = char::from(b'a' - 1 + key as u8);
                return write!(f, "ctrl-{letter}");
            }
            Key::Char(key) => return write!(f, "{key}"),
            Key::Up => "up",
            Key::Down => "down",
            Key::Left => "left",
            Key::Right => "right",
            Key::PageUp => "page-up",
            Key::PageDown => "page-down",
        };
        f.write_str(name)
    }
}

/// One line of the help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelpLine {
    /// Names a group of commands and the thing they act on.
    Heading {
        name: &'static str,
        what: &'static str,
    },
    /// The keys bound to a few commands, and what they do.
    Keys {
        keys: String,
        what: Cow<'static, str>,
    },
}

/// Keys that work after the prefix, and a word for what they do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyHint {
    pub keys: String,
    pub what: &'static str,
}

/// What a key after the prefix does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Splits the focused pane along its longer side.
    Open,
    OpenRight,
    OpenBelow,
    Close,
    /// Runs a finished kept pane's program again.
    Rerun,
    /// Makes the focused pane fill its workspace, or brings the splits back.
    Zoom,
    FocusLeft,
    FocusRight,
    FocusUp,
    FocusDown,
    /// Focuses the pane that had the focus before.
    LastPane,
    /// Swaps the focused pane with the one before it.
    SwapPrevious,
    SwapNext,
    /// Gives the panes of the workspace even shares.
    Equalize,
    WorkspaceUp,
    WorkspaceDown,
    /// The workspace that was active before.
    LastWorkspace,
    /// The workspace at this position, counting from 0 at the top.
    Workspace(usize),
    MovePaneUp,
    MovePaneDown,
    /// Makes the focused pane narrower.
    Shrink,
    Grow,
    ShrinkHeight,
    GrowHeight,
    Detach,
    /// Reads the configuration file again.
    Reload,
    /// A step through the focused pane's history.
    Scroll(Scroll),
    /// Lists the bound keys.
    Help,
    /// Asks for the focused pane's name.
    RenamePane,
    /// Asks for the active workspace's name.
    RenameWorkspace,
}

impl Command {
    /// Whether it can be run from outside the session: the others need someone
    /// at the keys, and settings are not reloaded on request.
    pub fn scriptable(self) -> bool {
        !matches!(
            self,
            Command::Detach
                | Command::Reload
                | Command::Help
                | Command::RenamePane
                | Command::RenameWorkspace
                | Command::Scroll(_)
        )
    }

    /// Whether it opens a pane, which a program can then be run in.
    pub fn opens(self) -> bool {
        matches!(
            self,
            Command::Open | Command::OpenRight | Command::OpenBelow
        )
    }

    /// Whether the command's key works again without the prefix.
    pub(super) fn repeats(self) -> bool {
        !matches!(
            self,
            Command::Open
                | Command::OpenRight
                | Command::OpenBelow
                | Command::Close
                | Command::Rerun
                | Command::Zoom
                | Command::LastPane
                | Command::LastWorkspace
                | Command::Equalize
                | Command::Workspace(_)
                | Command::Detach
                | Command::Reload
                | Command::Scroll(_)
                | Command::Help
                | Command::RenamePane
                | Command::RenameWorkspace
        )
    }
}

impl FromStr for Command {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        if let Some(&(_, command)) = NAMES.iter().find(|(name, _)| *name == text) {
            return Ok(command);
        }
        match text.strip_prefix("workspace-").map(str::as_bytes) {
            Some(&[digit @ b'1'..=b'9']) => Ok(Command::Workspace(usize::from(digit - b'1'))),
            _ => Err(format!("unknown command `{text}`")),
        }
    }
}

/// A program a key opens in a new pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// How the pane is opened.
    pub open: Command,
    /// The program and its arguments.
    pub argv: Vec<String>,
    /// Whether the pane stays after the program ends.
    pub keep: bool,
}

/// The prefix and the keys bound after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings {
    prefix: u8,
    keys: BTreeMap<Key, Command>,
    /// A key is here or in `keys`, never in both.
    programs: BTreeMap<Key, Program>,
}

impl Bindings {
    /// The default keys with `changes` made to them, where `None` unbinds. The
    /// prefix must be a `ctrl-` key that is not also bound.
    pub fn new(
        prefix: Key,
        changes: impl IntoIterator<Item = (Key, Option<Command>)>,
    ) -> Result<Bindings, String> {
        // Tab and Enter are control characters, but not `ctrl-` keys.
        let byte = match prefix {
            Key::Char(key @ '\0'..='\x1a') if key != '\t' && key != '\r' => key as u8,
            _ => return Err("the prefix must be a `ctrl-` key".into()),
        };
        let mut keys = defaults();
        for (key, command) in changes {
            match command {
                Some(command) => _ = keys.insert(key, command),
                None => _ = keys.remove(&key),
            }
        }
        if keys.contains_key(&prefix) {
            return Err(PREFIX_BOUND.into());
        }
        Ok(Bindings {
            prefix: byte,
            keys,
            programs: BTreeMap::new(),
        })
    }

    /// The same bindings with each key opening its program in place of what
    /// it did before. The prefix cannot be one of them.
    pub fn with_programs(
        mut self,
        programs: impl IntoIterator<Item = (Key, Program)>,
    ) -> Result<Bindings, String> {
        for (key, program) in programs {
            if key == Key::Char(char::from(self.prefix)) {
                return Err(PREFIX_BOUND.into());
            }
            self.keys.remove(&key);
            self.programs.insert(key, program);
        }
        Ok(self)
    }

    /// The byte the prefix key sends.
    pub fn prefix(&self) -> u8 {
        self.prefix
    }

    /// What `key` does after the prefix.
    pub fn get(&self, key: Key) -> Option<Command> {
        self.keys.get(&key).copied()
    }

    /// The program `key` opens after the prefix.
    pub fn program(&self, key: Key) -> Option<&Program> {
        self.programs.get(&key)
    }

    /// Each group under its heading, leaving out the commands without a key
    /// and whatever that empties. Programs end the first group.
    pub fn help(&self) -> Vec<HelpLine> {
        let mut help = Vec::new();
        for (at, group) in HELP.iter().enumerate() {
            let mut lines: Vec<HelpLine> = group
                .lines
                .iter()
                .filter_map(|&(commands, what)| {
                    let keys: Vec<String> = commands
                        .iter()
                        .filter_map(|&command| self.all_keys(command))
                        .collect();
                    (!keys.is_empty()).then(|| HelpLine::Keys {
                        keys: keys.join(" / "),
                        what: what.into(),
                    })
                })
                .collect();
            if at == 0 {
                lines.extend(self.programs.iter().map(program_line));
            }
            if !lines.is_empty() {
                help.push(HelpLine::Heading {
                    name: group.name,
                    what: group.what,
                });
                help.extend(lines);
            }
        }
        help
    }

    /// Every key of `command`, separated by spaces, or `None` if it has none.
    fn all_keys(&self, command: Command) -> Option<String> {
        let keys: Vec<String> = self
            .keys
            .iter()
            .filter(|&(_, &bound)| match command {
                Command::Workspace(_) => matches!(bound, Command::Workspace(_)),
                _ => bound == command,
            })
            .map(|(key, _)| key.to_string())
            .collect();
        (!keys.is_empty()).then(|| keys.join(" "))
    }

    /// The first key of `command`.
    fn key(&self, command: Command) -> Option<Key> {
        let (&key, _) = self.keys.iter().find(|&(_, &bound)| bound == command)?;
        Some(key)
    }

    /// The hints for the commands that have a key.
    pub fn hints(&self) -> Vec<KeyHint> {
        HINTS
            .iter()
            .filter_map(|&(commands, what)| {
                let keys: Vec<String> = commands
                    .iter()
                    .filter_map(|&command| self.key(command))
                    .map(|key| key.to_string())
                    .collect();
                (!keys.is_empty()).then(|| KeyHint {
                    keys: keys.join(" "),
                    what,
                })
            })
            .collect()
    }

    /// What an empty workspace says: that it is one, and the ways out.
    pub fn empty_hint(&self) -> Vec<String> {
        let ways = [
            (Command::Open, "open a pane"),
            (Command::WorkspaceUp, "workspace above"),
        ];
        let ways = ways.into_iter().filter_map(|(command, what)| {
            let keys = self.after_prefix(command)?;
            Some(format!("{keys}  {what}"))
        });
        std::iter::once("Empty workspace".to_string())
            .chain(ways)
            .collect()
    }

    /// The keys that run `command`, as `ctrl-b c`.
    fn after_prefix(&self, command: Command) -> Option<String> {
        let key = self.key(command)?;
        let prefix = Key::Char(char::from(self.prefix));
        Some(format!("{prefix} {key}"))
    }

    /// The keys that run a finished program again, or `None` if it has none.
    pub fn rerun_key(&self) -> Option<String> {
        self.after_prefix(Command::Rerun)
    }

    /// The keys that open the help, as `ctrl-b ?`, or `None` if it has none.
    pub fn help_key(&self) -> Option<String> {
        self.after_prefix(Command::Help)
    }
}

impl Default for Bindings {
    /// `Ctrl-b` and the keys bound to it.
    fn default() -> Self {
        Bindings {
            prefix: 0x02,
            keys: defaults(),
            programs: BTreeMap::new(),
        }
    }
}

/// The line of the help for a program key.
fn program_line((key, program): (&Key, &Program)) -> HelpLine {
    let mut what: String = program
        .argv
        .join(" ")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if what.chars().count() > PROGRAM_WIDTH {
        what = what.chars().take(PROGRAM_WIDTH - 1).collect();
        what.push('…');
    }
    HelpLine::Keys {
        keys: key.to_string(),
        what: what.into(),
    }
}

fn defaults() -> BTreeMap<Key, Command> {
    let named = [
        ('c', Command::Open),
        ('s', Command::OpenRight),
        ('v', Command::OpenBelow),
        ('x', Command::Close),
        ('a', Command::Rerun),
        ('z', Command::Zoom),
        ('h', Command::FocusLeft),
        ('l', Command::FocusRight),
        ('k', Command::FocusUp),
        ('j', Command::FocusDown),
        (';', Command::LastPane),
        ('\t', Command::LastWorkspace),
        ('<', Command::SwapPrevious),
        ('>', Command::SwapNext),
        ('e', Command::Equalize),
        ('K', Command::WorkspaceUp),
        ('J', Command::WorkspaceDown),
        ('{', Command::MovePaneUp),
        ('}', Command::MovePaneDown),
        ('-', Command::Shrink),
        ('=', Command::Grow),
        ('_', Command::ShrinkHeight),
        ('+', Command::GrowHeight),
        ('d', Command::Detach),
        ('r', Command::Reload),
        ('[', Command::Scroll(Scroll::Start)),
        ('?', Command::Help),
        (',', Command::RenamePane),
        ('.', Command::RenameWorkspace),
    ];
    let arrows = [
        (Key::Up, Command::FocusUp),
        (Key::Down, Command::FocusDown),
        (Key::Left, Command::FocusLeft),
        (Key::Right, Command::FocusRight),
        (Key::PageUp, Command::Scroll(Scroll::PageUp)),
    ];
    let digits = ('1'..='9').zip((0..).map(Command::Workspace));
    named
        .into_iter()
        .chain(digits)
        .map(|(key, command)| (Key::Char(key), command))
        .chain(arrows)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_from_their_bytes() {
        let cases: [(&[u8], Key); 10] = [
            (b"cx", Key::Char('c')),
            (b"\x01", Key::Char('\x01')),
            ("é!".as_bytes(), Key::Char('é')),
            ("漢字".as_bytes(), Key::Char('漢')),
            (b"\x1b[A", Key::Up),
            (b"\x1bOB", Key::Down),
            (b"\x1b[C", Key::Right),
            (b"\x1bOD", Key::Left),
            (b"\x1b[5~", Key::PageUp),
            (b"\x1b[6~", Key::PageDown),
        ];
        for (input, key) in cases {
            let used = match key {
                Key::Char(key) => key.len_utf8(),
                _ => input.len(),
            };
            assert_eq!(Key::read(input), Some((key, used)), "{input:?}");
        }
    }

    #[test]
    fn other_input_is_no_key() {
        let inputs: [&[u8]; 7] = [
            b"",
            b"\x1b",
            b"\x1ba",
            b"\x1b[15~",
            b"\x1b[1;5C",
            b"\xff",
            b"\xe6\xbc",
        ];
        for input in inputs {
            assert_eq!(Key::read(input), None, "{input:?}");
        }
    }

    #[test]
    fn every_spelling_names_its_key() {
        let cases = [
            ("a", Key::Char('a')),
            ("A", Key::Char('A')),
            ("-", Key::Char('-')),
            ("é", Key::Char('é')),
            ("space", Key::Char(' ')),
            ("enter", Key::Char('\r')),
            ("tab", Key::Char('\t')),
            ("up", Key::Up),
            ("down", Key::Down),
            ("left", Key::Left),
            ("right", Key::Right),
            ("page-up", Key::PageUp),
            ("page-down", Key::PageDown),
            ("ctrl-a", Key::Char('\x01')),
            ("ctrl-z", Key::Char('\x1a')),
            ("ctrl-space", Key::Char('\0')),
        ];
        for (text, key) in cases {
            assert_eq!(text.parse(), Ok(key), "{text}");
            assert_eq!(key.to_string(), text);
        }
    }

    #[test]
    fn other_spellings_are_named_in_the_error() {
        let texts = [
            "", " ", "\t", "ab", "Up", "esc", "alt-a", "ctrl-A", "ctrl-1", "ctrl-", "ctrl-i",
            "ctrl-m",
        ];
        for text in texts {
            let error = text.parse::<Key>().unwrap_err();
            assert!(error.contains(&format!("`{text}`")), "{text:?}: {error}");
        }
    }

    #[test]
    fn every_command_has_a_name() {
        for (name, command) in NAMES {
            assert_eq!(name.parse(), Ok(command), "{name}");
        }
        for at in 0..9 {
            let name = format!("workspace-{}", at + 1);
            assert_eq!(name.parse(), Ok(Command::Workspace(at)), "{name}");
        }
        for name in ["", "none", "Open", "workspace-0", "workspace-10"] {
            let error = name.parse::<Command>().unwrap_err();
            assert!(error.contains(&format!("`{name}`")), "{name:?}: {error}");
        }
    }

    fn heading(name: &'static str, what: &'static str) -> HelpLine {
        HelpLine::Heading { name, what }
    }

    fn line(keys: &str, what: &'static str) -> HelpLine {
        HelpLine::Keys {
            keys: keys.into(),
            what: what.into(),
        }
    }

    #[test]
    fn help_groups_every_command() {
        let help = Bindings::default().help();
        for (name, command) in NAMES {
            let times = HELP
                .iter()
                .flat_map(|group| group.lines)
                .flat_map(|&(commands, _)| commands)
                .filter(|&&listed| listed == command)
                .count();
            assert_eq!(times, 1, "{name}");
        }
        // With its border, the box fits 23 rows.
        assert!(help.len() <= 20, "{}", help.len());
        assert_eq!(help[0], heading("Panes", "splitting the screen"));
        assert!(help.contains(&line("h left / l right", "focus left / right")));
        assert!(help.contains(&line("1 2 3 4 5 6 7 8 9", "go to")));
    }

    #[test]
    fn help_leaves_out_what_has_no_key() {
        let unbound = ['d', 'r', '?', '[', 'K'].map(|key| (Key::Char(key), None));
        let page_up = (Key::PageUp, None);
        let changes = unbound.into_iter().chain([page_up]);
        let bindings = Bindings::new(Key::Char('\x01'), changes).unwrap();
        let help = bindings.help();
        // The whole of the last group.
        assert!(!help.contains(&heading("Session", "keeps running when detached")));
        // One command of a line.
        assert!(help.contains(&line("J / tab", "above / below / last")));
        assert_eq!(bindings.help_key(), None);
        assert_eq!(Bindings::default().help_key().as_deref(), Some("ctrl-b ?"));
    }

    #[test]
    fn help_lists_programs_after_the_panes() {
        let (long, odd) = ("a".repeat(41), "b\x1b[2J\n");
        let programs = [
            (Key::Char('g'), program("lazygit")),
            (Key::Char('m'), program(&long)),
            (Key::Char('n'), program(odd)),
        ];
        let bindings = Bindings::default().with_programs(programs).unwrap();
        let help = bindings.help();
        let next = help
            .iter()
            .position(|at| *at == heading("Workspaces", "screens above and below"))
            .unwrap();
        let cut = format!("{}…", "a".repeat(39));
        assert_eq!(
            help[next - 3..next],
            [
                line("g", "lazygit"),
                HelpLine::Keys {
                    keys: "m".into(),
                    what: cut.into(),
                },
                line("n", "b [2J "),
            ]
        );
    }

    #[test]
    fn programs_alone_keep_their_heading() {
        let unbound = defaults().into_keys().map(|key| (key, None));
        let bindings = Bindings::new(Key::Char('\x01'), unbound)
            .unwrap()
            .with_programs([(Key::Char('g'), program("lazygit"))])
            .unwrap();
        assert_eq!(
            bindings.help(),
            [
                heading("Panes", "splitting the screen"),
                line("g", "lazygit"),
            ]
        );
    }

    fn hints(bindings: &Bindings) -> Vec<String> {
        bindings
            .hints()
            .iter()
            .map(|hint| format!("{} {}", hint.keys, hint.what))
            .collect()
    }

    #[test]
    fn hints_name_the_first_key_of_each_command() {
        assert_eq!(
            hints(&Bindings::default()),
            [
                "c new",
                "s v split",
                "x close",
                "h j k l focus",
                "z zoom",
                "[ scroll",
                "K J workspace",
                "d detach",
                "? all keys",
            ]
        );
    }

    #[test]
    fn hints_follow_the_changes() {
        let changes = [
            (Key::Char('c'), None),
            (Key::Char('n'), Some(Command::Open)),
            (Key::Char('x'), None),
            (Key::Char('h'), None),
            (Key::Char('K'), None),
        ];
        let bindings = Bindings::new(Key::Char('\x01'), changes).unwrap();
        let hints = hints(&bindings);
        assert_eq!(hints[..3], ["n new", "s v split", "left j k l focus"]);
        assert!(hints.contains(&"J workspace".to_string()));
        assert_eq!(
            bindings.empty_hint(),
            ["Empty workspace", "ctrl-a n  open a pane"]
        );
    }

    #[test]
    fn an_empty_workspace_says_how_to_leave_it() {
        assert_eq!(
            Bindings::default().empty_hint(),
            [
                "Empty workspace",
                "ctrl-b c  open a pane",
                "ctrl-b K  workspace above",
            ]
        );
    }

    #[test]
    fn changes_are_merged_over_the_defaults() {
        let changes = [
            (Key::Char('c'), None),
            (Key::Char('n'), Some(Command::Open)),
            (Key::Char('x'), Some(Command::Detach)),
        ];
        let bindings = Bindings::new(Key::Char('\x01'), changes).unwrap();
        assert_eq!(bindings.prefix(), 0x01);
        assert_eq!(bindings.get(Key::Char('c')), None);
        assert_eq!(bindings.get(Key::Char('n')), Some(Command::Open));
        assert_eq!(bindings.get(Key::Char('x')), Some(Command::Detach));
        assert_eq!(bindings.get(Key::Left), Some(Command::FocusLeft));
    }

    #[test]
    fn no_changes_are_the_default() {
        let bindings = Bindings::new(Key::Char('\x02'), []);
        assert_eq!(bindings, Ok(Bindings::default()));
    }

    #[test]
    fn the_prefix_must_be_a_ctrl_key() {
        for key in [Key::Char('a'), Key::Char('\t'), Key::Char('\r'), Key::Up] {
            assert!(Bindings::new(key, []).is_err(), "{key:?}");
        }
        assert_eq!(Bindings::new(Key::Char('\0'), []).unwrap().prefix(), 0);
    }

    #[test]
    fn the_prefix_cannot_be_bound() {
        let prefix = Key::Char('\x01');
        assert!(Bindings::new(prefix, [(prefix, Some(Command::Open))]).is_err());
        assert!(Bindings::new(prefix, [(prefix, None)]).is_ok());
    }

    fn program(name: &str) -> Program {
        Program {
            open: Command::Open,
            argv: vec![name.to_string()],
            keep: false,
        }
    }

    #[test]
    fn a_program_key_runs_no_command() {
        let (taken, free) = (Key::Char('c'), Key::Char('g'));
        let programs = [(taken, program("htop")), (free, program("lazygit"))];
        let bindings = Bindings::default().with_programs(programs).unwrap();
        assert_eq!(bindings.get(taken), None);
        assert_eq!(bindings.program(taken), Some(&program("htop")));
        assert_eq!(bindings.program(free), Some(&program("lazygit")));
        assert_eq!(bindings.program(Key::Char('x')), None);
    }

    #[test]
    fn the_prefix_cannot_open_a_program() {
        let prefix = Key::Char('\x01');
        let bindings = Bindings::new(prefix, []).unwrap();
        assert_eq!(
            bindings.with_programs([(prefix, program("htop"))]),
            Err(Bindings::new(prefix, [(prefix, Some(Command::Open))]).unwrap_err())
        );
    }
}

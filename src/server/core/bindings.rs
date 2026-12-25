//! The keys that work after the prefix, and what they are called.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::term::Scroll;

const ESC: u8 = 0x1b;

/// Commands that are named without a number.
const NAMES: [(&str, Command); 18] = [
    ("open", Command::Open),
    ("open-below", Command::OpenBelow),
    ("close", Command::Close),
    ("focus-left", Command::FocusLeft),
    ("focus-right", Command::FocusRight),
    ("focus-up", Command::FocusUp),
    ("focus-down", Command::FocusDown),
    ("workspace-up", Command::WorkspaceUp),
    ("workspace-down", Command::WorkspaceDown),
    ("move-column-up", Command::MoveColumnUp),
    ("move-column-down", Command::MoveColumnDown),
    ("cycle-width", Command::CycleWidth),
    ("shrink", Command::Shrink),
    ("grow", Command::Grow),
    ("detach", Command::Detach),
    ("scroll", Command::Scroll(Scroll::Start)),
    ("scroll-page-up", Command::Scroll(Scroll::PageUp)),
    ("help", Command::Help),
];

/// What the help says of each command, in the order it lists them.
/// `Workspace(0)` stands for every position.
const HELP: [(Command, &str); 19] = [
    (Command::Open, "open a pane"),
    (Command::OpenBelow, "open a pane below"),
    (Command::Close, "close the pane"),
    (Command::FocusLeft, "focus left"),
    (Command::FocusRight, "focus right"),
    (Command::FocusUp, "focus up"),
    (Command::FocusDown, "focus down"),
    (Command::WorkspaceUp, "workspace above"),
    (Command::WorkspaceDown, "workspace below"),
    (Command::Workspace(0), "go to workspace"),
    (Command::MoveColumnUp, "move column up"),
    (Command::MoveColumnDown, "move column down"),
    (Command::CycleWidth, "cycle width"),
    (Command::Shrink, "shrink column"),
    (Command::Grow, "grow column"),
    (Command::Scroll(Scroll::Start), "scroll mode"),
    (Command::Scroll(Scroll::PageUp), "scroll up a page"),
    (Command::Detach, "detach"),
    (Command::Help, "help"),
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

/// One line of the help: a command and the keys bound to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpLine {
    pub keys: String,
    pub what: &'static str,
}

/// What a key after the prefix does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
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
    /// Lists the bound keys.
    Help,
}

impl Command {
    /// Whether the command's key works again without the prefix.
    pub(super) fn repeats(self) -> bool {
        !matches!(
            self,
            Command::Open
                | Command::OpenBelow
                | Command::Close
                | Command::Workspace(_)
                | Command::Detach
                | Command::Scroll(_)
                | Command::Help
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

/// The prefix and the keys bound after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings {
    prefix: u8,
    keys: BTreeMap<Key, Command>,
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
            return Err("the prefix cannot also be bound to a command".into());
        }
        Ok(Bindings { prefix: byte, keys })
    }

    /// The byte the prefix key sends.
    pub fn prefix(&self) -> u8 {
        self.prefix
    }

    /// What `key` does after the prefix.
    pub fn get(&self, key: Key) -> Option<Command> {
        self.keys.get(&key).copied()
    }

    /// A line for each command that has a key, the workspaces sharing one.
    pub fn help(&self) -> Vec<HelpLine> {
        HELP.iter()
            .filter_map(|&(command, what)| {
                let keys: Vec<String> = self
                    .keys
                    .iter()
                    .filter(|&(_, &bound)| match command {
                        Command::Workspace(_) => matches!(bound, Command::Workspace(_)),
                        _ => bound == command,
                    })
                    .map(|(key, _)| key.to_string())
                    .collect();
                (!keys.is_empty()).then(|| HelpLine {
                    keys: keys.join(" "),
                    what,
                })
            })
            .collect()
    }

    /// The keys that open the help, as `ctrl-b ?`, or `None` if it has none.
    pub fn help_key(&self) -> Option<String> {
        let (key, _) = self
            .keys
            .iter()
            .find(|&(_, &command)| command == Command::Help)?;
        let prefix = Key::Char(char::from(self.prefix));
        Some(format!("{prefix} {key}"))
    }
}

impl Default for Bindings {
    /// `Ctrl-b` and the keys bound to it.
    fn default() -> Self {
        Bindings {
            prefix: 0x02,
            keys: defaults(),
        }
    }
}

fn defaults() -> BTreeMap<Key, Command> {
    let named = [
        ('c', Command::Open),
        ('v', Command::OpenBelow),
        ('x', Command::Close),
        ('h', Command::FocusLeft),
        ('l', Command::FocusRight),
        ('k', Command::FocusUp),
        ('j', Command::FocusDown),
        ('K', Command::WorkspaceUp),
        ('J', Command::WorkspaceDown),
        ('{', Command::MoveColumnUp),
        ('}', Command::MoveColumnDown),
        ('r', Command::CycleWidth),
        ('-', Command::Shrink),
        ('=', Command::Grow),
        ('d', Command::Detach),
        ('[', Command::Scroll(Scroll::Start)),
        ('?', Command::Help),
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

    #[test]
    fn help_lists_every_bound_command_once() {
        let help = Bindings::default().help();
        assert_eq!(help.len(), HELP.len());
        for (name, command) in NAMES {
            assert!(HELP.iter().any(|&(listed, _)| listed == command), "{name}");
        }
        let keys = |what| help.iter().find(|line| line.what == what).unwrap();
        assert_eq!(keys("focus left").keys, "h left");
        assert_eq!(keys("go to workspace").keys, "1 2 3 4 5 6 7 8 9");
    }

    #[test]
    fn help_follows_the_changes() {
        let changes = [(Key::Char('d'), None), (Key::Char('?'), None)];
        let bindings = Bindings::new(Key::Char('\x01'), changes).unwrap();
        assert!(bindings.help().iter().all(|line| line.what != "detach"));
        assert_eq!(bindings.help_key(), None);
        assert_eq!(Bindings::default().help_key().as_deref(), Some("ctrl-b ?"));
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
}
